//! The table that everything on a thread lives in, and the frame step.
//!
//! One rule keeps this safe: the table is never borrowed while user code runs or a user's value is
//! dropped, because that code may use signals itself.

use slotmap::{SlotMap, new_key_type};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    mem::take,
    panic::{AssertUnwindSafe, Location, catch_unwind},
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    thread::{ThreadId, current},
};

/// The most rounds in one frame. What's left after that waits for the next frame.
pub const MAX_ROUNDS: usize = 100;
/// The most effects that run in one frame. What's left after that waits for the next frame.
pub const MAX_DELIVERIES: usize = 100_000;

new_key_type! {
    pub(crate) struct Key;
}

/// The message when something is made inside of something that's gone.
const OWNER_GONE: &str = "the component this belongs to is gone";

/// Where something was made, for messages.
pub(crate) type Line = &'static Location<'static>;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Scope,
    Signal,
    Derived,
    Effect,
}

/// Whether something is up to date, ordered by how much there is to do.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(crate) enum State {
    /// Up to date. Signals and scopes always are.
    Clean,
    /// Something it read may come out different.
    Check,
    /// Something it read is different.
    Dirty,
}

struct Node {
    kind: Kind,
    made_at: Line,
    /// Counts up. Effects run in this order, so one always runs before the effects it made.
    order: u64,
    value: Option<Rc<dyn Any>>,
    /// Returns whether the result is different, so that whatever reads it has to run too.
    run: Option<Rc<dyn Fn() -> bool>>,
    state: State,
    /// What the last run read, in that order.
    sources: Vec<Key>,
    /// What read this in its last run.
    readers: BTreeSet<Key>,
    parent: Option<Key>,
    /// What goes away with it, in the order it was made.
    owned: BTreeMap<u64, Owned>,
}

enum Owned {
    Node(Key),
    Cleanup(Box<dyn FnOnce()>),
}

type Nodes = SlotMap<Key, Node>;

pub(crate) struct Runtime {
    nodes: RefCell<Nodes>,
    /// Never removed. Owns everything that's made outside of a scope or effect.
    root: Key,
    next_order: Cell<u64>,
    /// What follows the signals that are read now.
    reader: Cell<Option<Key>>,
    /// What owns the things that are made now.
    owner: Cell<Key>,
    /// The effects for the next round.
    queue: RefCell<BTreeSet<(u64, Key)>>,
    /// Whether code is running that a frame could get in the way of, such as an effect.
    busy: Cell<bool>,
    round: Cell<usize>,
    /// The signals written during this frame, by when they were made, and the last round that did
    /// it.
    written: RefCell<BTreeMap<u64, (Key, usize)>>,
    /// The panics since the last report.
    panics: RefCell<Vec<Panic>>,
    /// The signals behind the globals.
    globals: RefCell<HashMap<usize, Key>>,
    inbox: Arc<Inbox>,
}

/// Changes from other threads, waiting for the next frame.
#[derive(Default)]
pub(crate) struct Inbox(Mutex<Vec<Change>>);

/// The line that made the signal, and what to do.
type Change = (Line, Box<dyn FnOnce() + Send>);

/// The thread that `claim_thread` picked.
static CLAIMED: OnceLock<ThreadId> = OnceLock::new();

/// Makes the current thread the only one where signals work, for as long as the mod runs.
///
/// Using a signal on another thread panics from then on. Without this, every thread has signals of
/// its own, so that tests can run at the same time. Call it before anything else, because a thread
/// that has already used signals keeps its own.
#[track_caller]
pub fn claim_thread() {
    let claimed = *CLAIMED.get_or_init(|| current().id());
    assert!(claimed == current().id(), "another thread is already the main thread");
}

/// This thread's table, made on first use.
#[track_caller]
pub(crate) fn rt() -> &'static Runtime {
    thread_local! {
        // Never freed, because a value that's dropped when the thread ends may still use signals.
        static RT: Option<&'static Runtime> = CLAIMED
            .get()
            .is_none_or(|&claimed| claimed == current().id())
            .then(|| &*Box::leak(Box::new(Runtime::new())));
    }
    let Some(rt) = RT.with(|rt| *rt) else {
        panic!(
            "signals only work on the main thread. Call `.remote()` there, and use what it returns \
             on this thread"
        )
    };
    rt
}

impl Runtime {
    fn new() -> Self {
        let mut nodes = SlotMap::with_key();
        let root = nodes.insert(Node::new(Kind::Scope, Location::caller(), 0, None, None));
        Runtime {
            nodes: RefCell::new(nodes),
            root,
            next_order: Cell::new(1),
            reader: Cell::new(None),
            owner: Cell::new(root),
            queue: RefCell::default(),
            busy: Cell::new(false),
            round: Cell::new(0),
            written: RefCell::default(),
            panics: RefCell::default(),
            globals: RefCell::default(),
            inbox: Arc::default(),
        }
    }

    #[track_caller]
    pub fn add(&self, kind: Kind, made_at: Line, value: Option<Rc<dyn Any>>, parent: Key) -> Key {
        let order = self.next_order();
        let mut nodes = self.nodes.borrow_mut();
        assert!(nodes.contains_key(parent), "{OWNER_GONE}");
        let key = nodes.insert(Node::new(kind, made_at, order, value, Some(parent)));
        nodes[parent].owned.insert(order, Owned::Node(key));
        key
    }

    fn next_order(&self) -> u64 {
        let order = self.next_order.get();
        self.next_order.set(order + 1);
        order
    }

    /// Sets what an effect or a derived value does when it runs.
    pub fn set_run(&self, key: Key, run: impl Fn() -> bool + 'static) {
        self.nodes.borrow_mut()[key].run = Some(Rc::new(run));
    }

    /// Adds something to do before the current owner runs again or goes away.
    #[track_caller]
    pub fn on_cleanup(&self, f: Box<dyn FnOnce()>) {
        let mut nodes = self.nodes.borrow_mut();
        let Some(owner) = nodes.get_mut(self.owner.get()) else { panic!("{OWNER_GONE}") };
        owner.owned.insert(self.next_order(), Owned::Cleanup(f));
    }

    /// The signal behind a global. The first time, it's made with the value from `init`.
    pub fn global(&self, id: usize, made_at: Line, init: impl FnOnce() -> Rc<dyn Any>) -> Key {
        if let Some(&key) = self.globals.borrow().get(&id) {
            return key;
        }
        let value = self.busy(|| self.within(None, self.root, init));
        let key = self.add(Kind::Signal, made_at, Some(value), self.root);
        self.globals.borrow_mut().insert(id, key);
        key
    }

    pub fn inbox(&self) -> Arc<Inbox> {
        self.inbox.clone()
    }

    pub fn exists(&self, key: Key) -> bool {
        self.nodes.borrow().contains_key(key)
    }

    /// What the things that are made now belong to.
    pub fn owner(&self) -> Key {
        self.owner.get()
    }

    /// The cell a value sits in, so that using the value doesn't borrow the table.
    #[track_caller]
    pub fn value<T: 'static>(&self, key: Key, what: &str, made_at: Line) -> Rc<RefCell<T>> {
        let value = self.nodes.borrow().get(key).and_then(|node| node.value.clone());
        let Some(value) = value else {
            panic!(
                "the {what} made at {made_at} is gone, because the component it belonged to is gone"
            )
        };
        value.downcast().expect("a handle knows the type of its value")
    }

    /// Runs `f` with `reader` following what it reads and `owner` owning what it makes.
    pub fn within<R>(&self, reader: Option<Key>, owner: Key, f: impl FnOnce() -> R) -> R {
        let (old_reader, old_owner) = (self.reader.replace(reader), self.owner.replace(owner));
        let _restore = AtEnd(|| {
            self.reader.set(old_reader);
            self.owner.set(old_owner);
        });
        f()
    }

    /// Runs `f`, and has frames wait until it's done.
    pub fn busy<R>(&self, f: impl FnOnce() -> R) -> R {
        let before = self.busy.replace(true);
        let _restore = AtEnd(|| self.busy.set(before));
        f()
    }

    /// Makes whatever is running now follow `source`.
    pub fn track(&self, source: Key) {
        let Some(reader) = self.reader.get() else { return };
        let mut nodes = self.nodes.borrow_mut();
        // An effect that removed itself goes on until its end, but there's nothing left to link.
        if !nodes.contains_key(reader) {
            return;
        }
        let Some(node) = nodes.get_mut(source) else { return };
        let up_to_date = node.state == State::Clean;
        if node.readers.insert(reader) {
            nodes[reader].sources.push(source);
        }
        // A derived value that changes a signal after reading it is out of date right away.
        if !up_to_date {
            self.mark(&mut nodes, vec![(reader, State::Check)]);
        }
    }

    /// Marks everything that depends on `key`. Direct readers must run. Whatever reads those must
    /// check first.
    pub fn changed(&self, key: Key) {
        let mut nodes = self.nodes.borrow_mut();
        let Some(node) = nodes.get(key) else { return };
        if self.busy.get() && node.kind == Kind::Signal {
            self.written.borrow_mut().insert(node.order, (key, self.round.get()));
        }
        let readers = node.readers.iter().map(|&reader| (reader, State::Dirty)).collect();
        self.mark(&mut nodes, readers);
    }

    /// Stops at what's already marked, so whatever reads something that's marked must be marked
    /// too. Otherwise it would never hear of a change again.
    fn mark(&self, nodes: &mut Nodes, mut todo: Vec<(Key, State)>) {
        while let Some((key, state)) = todo.pop() {
            let Some(node) = nodes.get_mut(key) else { continue };
            if node.state >= state {
                continue;
            }
            let was_clean = node.state == State::Clean;
            node.state = state;
            if was_clean {
                if node.kind == Kind::Effect {
                    self.queue.borrow_mut().insert((node.order, key));
                }
                todo.extend(node.readers.iter().map(|&reader| (reader, State::Check)));
            }
        }
    }

    /// Brings something up to date. Returns whether it ran.
    pub fn refresh(&self, key: Key) -> bool {
        let mut must_run = self.state(key) == State::Dirty;
        if self.state(key) == State::Check {
            let sources = self.nodes.borrow()[key].sources.clone();
            // In the order it read them. One that comes out different marks this one `Dirty`.
            let mut different = |&source| {
                self.refresh(source);
                self.state(key) == State::Dirty
            };
            // One that changes a signal may put an earlier one out of date again.
            let out_of_date = |&source| self.state(source) != State::Clean;
            must_run = sources.iter().any(&mut different) || sources.iter().any(out_of_date);
        }
        self.set_state(key, State::Clean);
        if must_run {
            self.run(key);
        }
        must_run
    }

    fn run(&self, key: Key) {
        self.clear(key);
        let Some(run) = self.nodes.borrow().get(key).and_then(|node| node.run.clone()) else {
            return;
        };
        if self.busy(|| self.within(Some(key), key, || run())) {
            self.changed(key);
        }
    }

    /// Forgets what something read and ends what it owns, so that it can run again.
    fn clear(&self, key: Key) {
        let mut nodes = self.nodes.borrow_mut();
        // Before the cleanups, or one that writes a signal could mark this again.
        unlink(&mut nodes, key);
        let Some(node) = nodes.get_mut(key) else { return };
        let (made_at, owned) = (node.made_at, take(&mut node.owned));
        drop(nodes);
        self.end(made_at, owned);
    }

    /// Removes something, together with everything it owns.
    pub fn dispose(&self, key: Key) {
        let mut nodes = self.nodes.borrow_mut();
        unlink(&mut nodes, key);
        // Before the cleanups, so that they can't add anything to it.
        let Some(mut node) = nodes.remove(key) else { return };
        if let Some(parent) = node.parent.and_then(|parent| nodes.get_mut(parent)) {
            parent.owned.remove(&node.order);
        }
        drop(nodes);
        self.end(node.made_at, take(&mut node.owned));
        self.contain(node.made_at, || drop(node));
    }

    /// Goes backwards, as Rust does with variables, so that a cleanup can still use everything that
    /// was there when it was added.
    fn end(&self, made_at: Line, owned: BTreeMap<u64, Owned>) {
        for owned in owned.into_values().rev() {
            match owned {
                Owned::Node(key) => self.dispose(key),
                Owned::Cleanup(f) => _ = self.contain(made_at, f),
            }
        }
    }

    /// Something that's gone counts as up to date.
    fn state(&self, key: Key) -> State {
        self.nodes.borrow().get(key).map_or(State::Clean, |node| node.state)
    }

    fn set_state(&self, key: Key, state: State) {
        if let Some(node) = self.nodes.borrow_mut().get_mut(key) {
            node.state = state;
        }
    }

    /// Runs `f` outside of whatever is running now. A panic goes into the next report instead of
    /// further up. Returns whether there was one.
    pub fn contain(&self, made_at: Line, f: impl FnOnce()) -> bool {
        let f = || self.busy(|| self.within(None, self.root, f));
        let Err(panic) = catch_unwind(AssertUnwindSafe(f)) else { return false };
        self.panics.borrow_mut().push(Panic { made_at, message: message(&*panic) });
        true
    }

    fn deliver(&self) -> FrameReport {
        let mut report = FrameReport::default();
        for (made_at, change) in self.inbox.take() {
            self.contain(made_at, change);
        }
        self.written.borrow_mut().clear();
        loop {
            let mut round = self.queue.take();
            if round.is_empty() {
                return report;
            }
            if report.rounds == MAX_ROUNDS {
                return self.cut_off(report, round);
            }
            report.rounds += 1;
            self.round.set(report.rounds);
            while let Some((order, key)) = round.pop_first() {
                // Another effect in this round may have removed it.
                let made_at = self.nodes.borrow().get(key).map(|node| node.made_at);
                let Some(made_at) = made_at else { continue };
                if report.deliveries == MAX_DELIVERIES {
                    round.insert((order, key));
                    return self.cut_off(report, round);
                }
                let mut ran = false;
                let panicked = self.contain(made_at, || ran = self.refresh(key));
                report.deliveries += usize::from(ran || panicked);
            }
        }
    }

    /// Leaves the rest for the next frame.
    fn cut_off(&self, report: FrameReport, rest: BTreeSet<(u64, Key)>) -> FrameReport {
        self.queue.borrow_mut().extend(rest);
        let (nodes, written) = (self.nodes.borrow(), self.written.borrow());
        // Only the last ten rounds. What changed earlier has settled since.
        let unsettled = written
            .values()
            .filter(|&&(_, round)| round + 10 > report.rounds)
            .filter_map(|&(key, _)| nodes.get(key))
            .map(|node| node.made_at)
            .collect();
        FrameReport { cut_off: true, unsettled, ..report }
    }
}

/// Makes something follow nothing.
fn unlink(nodes: &mut Nodes, key: Key) {
    let Some(node) = nodes.get_mut(key) else { return };
    for source in take(&mut node.sources) {
        if let Some(source) = nodes.get_mut(source) {
            source.readers.remove(&key);
        }
    }
}

impl Inbox {
    pub fn send(&self, made_at: Line, change: impl FnOnce() + Send + 'static) {
        self.changes().push((made_at, Box::new(change)));
    }

    /// Everything that has arrived. Taken out as a whole, because a change may send another one.
    fn take(&self) -> Vec<Change> {
        take(&mut *self.changes())
    }

    fn changes(&self) -> MutexGuard<'_, Vec<Change>> {
        self.0.lock().expect("nothing panics while it holds the lock")
    }
}

impl Node {
    fn new(
        kind: Kind,
        made_at: Line,
        order: u64,
        value: Option<Rc<dyn Any>>,
        parent: Option<Key>,
    ) -> Self {
        // Effects and derived values haven't run yet.
        let state = match kind {
            Kind::Scope | Kind::Signal => State::Clean,
            Kind::Derived | Kind::Effect => State::Dirty,
        };
        Node {
            kind,
            made_at,
            order,
            value,
            run: None,
            state,
            sources: Vec::new(),
            readers: BTreeSet::new(),
            parent,
            owned: BTreeMap::new(),
        }
    }
}

/// What one frame did.
#[derive(Debug, Default)]
pub struct FrameReport {
    /// How often the frame went through the effects. More than one means that effects wrote signals.
    pub rounds: usize,
    /// How many effects ran.
    pub deliveries: usize,
    /// Whether the frame reached a limit and left the rest for the next one.
    pub cut_off: bool,
    /// If it was cut off, the lines that made the signals that kept changing until then.
    pub unsettled: Vec<&'static Location<'static>>,
    /// The panics since the last report. Everything else still ran.
    pub panics: Vec<Panic>,
}

/// A panic that was caught.
#[derive(Debug)]
pub struct Panic {
    /// The line that made what panicked.
    pub made_at: &'static Location<'static>,
    /// The panic's own text.
    pub message: String,
}

/// Delivers every change since the last call, until nothing is left to do. Call it once per frame.
///
/// Each effect that read a changed signal runs once per round, with the latest values. If that
/// changes more signals, there's another round, up to [`MAX_ROUNDS`] and [`MAX_DELIVERIES`].
///
/// A call from inside an effect, a cleanup or anything else that shouldn't be interrupted does
/// nothing. The next one delivers its changes.
pub fn frame() -> FrameReport {
    let rt = rt();
    if rt.busy.get() {
        return FrameReport::default();
    }
    let mut report = rt.busy(|| rt.deliver());
    report.panics = rt.panics.take();
    report
}

/// How much there is on this thread, for tests: signals, derived values, effects and scopes, the
/// links between them, and what they own.
#[doc(hidden)]
pub fn live_count() -> usize {
    let nodes = rt().nodes.borrow();
    nodes.values().map(|node| 1 + node.readers.len() + node.sources.len() + node.owned.len()).sum()
}

/// The text of a panic.
pub(crate) fn message(panic: &(dyn Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<String>() {
        text.clone()
    } else if let Some(text) = panic.downcast_ref::<&str>() {
        text.to_string()
    } else {
        "a panic without a message".into()
    }
}

/// Runs a closure at the end of a block, also when the block panics.
struct AtEnd<F: Fn()>(F);

impl<F: Fn()> Drop for AtEnd<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}
