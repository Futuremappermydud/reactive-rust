//! The table that everything on a thread lives in, and the frame step.
//!
//! One rule keeps this safe: the table is never borrowed while user code runs or a user's value is
//! dropped, because that code may use signals itself.

use slotmap::{SlotMap, new_key_type};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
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
/// How deeply derived values may call into each other on the Rust stack before stopping instead of
/// overflowing the stack.
pub(crate) const MAX_DEPTH: usize = 200;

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
    /// Whether this scope's subtree is paused (effects stay dirty until resumed).
    paused: bool,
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
    /// The signals behind the globals. `None` while the first value is being worked out.
    globals: RefCell<BTreeMap<usize, Option<Key>>>,
    /// What's being brought up to date right now, with `root` as a wall put there by `contain`.
    refreshing: RefCell<Vec<Key>>,
    /// How deeply `run` is nested on the Rust call stack.
    call_depth: Cell<usize>,
    /// Where a panic re-thrown by a derived value originally came from.
    last_derived_panic: Cell<Option<Line>>,
    /// The name of the component whose body is currently running, for debug read warnings.
    component_body: Cell<Option<&'static str>>,
    /// Debug warnings recorded since the last `take_warnings()` call.
    warnings: RefCell<Vec<ReadWarning>>,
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
#[cfg_attr(
    target_os = "android",
    allow(
        clippy::missing_const_for_thread_local,
        reason = "the Android thread_local! expansion triggers this even with a const initializer"
    )
)]
pub(crate) fn rt() -> &'static Runtime {
    // `const`-initialized and `Copy` (no destructor) so Android uses native ELF TLS instead of
    // consuming one of bionic's 128 `pthread_key_t` slots.
    thread_local! {
        // Never freed, because a value that's dropped when the thread ends may still use signals.
        static RT: Cell<Option<Option<&'static Runtime>>> = const { Cell::new(None) };
    }
    let cached = RT.with(|cell| {
        if let Some(slot) = cell.get() {
            slot
        } else {
            let slot = CLAIMED
                .get()
                .is_none_or(|&claimed| claimed == current().id())
                .then(|| &*Box::leak(Box::new(Runtime::new())));
            cell.set(Some(slot));
            slot
        }
    });
    let Some(rt) = cached else {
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
            refreshing: RefCell::default(),
            call_depth: Cell::new(0),
            last_derived_panic: Cell::new(None),
            component_body: Cell::new(None),
            warnings: RefCell::default(),
            inbox: Arc::default(),
        }
    }

    #[track_caller]
    pub fn add(&self, kind: Kind, made_at: Line, value: Option<Rc<dyn Any>>, parent: Key) -> Key {
        let order = self.next_order();
        let mut nodes = self.nodes.borrow_mut();
        if !nodes.contains_key(parent) {
            drop(nodes);
            panic!("{OWNER_GONE}");
        }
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
        let Some(owner) = nodes.get_mut(self.owner.get()) else {
            drop(nodes);
            panic!("{OWNER_GONE}");
        };
        owner.owned.insert(self.next_order(), Owned::Cleanup(f));
    }

    /// The signal behind a global. The first time, it's made with the value from `init`.
    #[track_caller]
    pub fn global(&self, id: usize, made_at: Line, init: impl FnOnce() -> Rc<dyn Any>) -> Key {
        match self.globals.borrow().get(&id).copied() {
            Some(Some(key)) => return key,
            Some(None) => panic!("the first value of the global made at {made_at} reads itself"),
            None => {}
        }
        self.globals.borrow_mut().insert(id, None);
        let _undo = AtEnd(|| {
            let mut globals = self.globals.borrow_mut();
            if globals.get(&id) == Some(&None) {
                globals.remove(&id);
            }
        });
        let value = self.busy(|| self.within(None, self.root, init));
        let key = self.add(Kind::Signal, made_at, Some(value), self.root);
        self.globals.borrow_mut().insert(id, Some(key));
        key
    }

    /// Removes a global's signal, used only when a `const` global is dropped.
    pub fn remove_global(&self, id: usize) {
        if let Some(Some(key)) = self.globals.borrow_mut().remove(&id) {
            self.dispose(key);
        }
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

    /// Runs `f` while marking that a component's body is executing (so reading a signal outside
    /// `ui!` / `derived` / `effect` warns in debug builds).
    pub fn in_component<R>(&self, name: Option<&'static str>, f: impl FnOnce() -> R) -> R {
        let old = self.component_body.replace(name);
        let _restore = AtEnd(|| self.component_body.set(old));
        f()
    }

    /// Runs `f`, and has frames wait until it's done.
    pub fn busy<R>(&self, f: impl FnOnce() -> R) -> R {
        let before = self.busy.replace(true);
        let _restore = AtEnd(|| self.busy.set(before));
        f()
    }

    /// Makes whatever is running now follow `source`.
    #[track_caller]
    pub fn track(&self, source: Key) {
        let Some(reader) = self.reader.get() else {
            #[cfg(debug_assertions)]
            if let Some(component) = self.component_body.get() {
                let read_at = Location::caller();
                let made_at = self.nodes.borrow().get(source).map(|n| n.made_at);
                if let Some(made_at) = made_at {
                    self.warnings.borrow_mut().push(ReadWarning {
                        component,
                        made_at,
                        read_at,
                        message: format!(
                            "signal made at {made_at} was read in `{component}` at {read_at} \
                             outside of a live property, `derived`, or `effect`, so it will not \
                             update. Use `.peek()` if you only want its initial value"
                        ),
                    });
                }
            }
            return;
        };
        if reader == source {
            return;
        }
        let looped = self.is_refreshing(source);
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
        // An effect made while the value it reads is still being worked out may catch the loop
        // panic; if the value then comes out unchanged, nobody else would tell the effect.
        if looped && nodes[reader].kind == Kind::Effect {
            self.mark(&mut nodes, vec![(reader, State::Dirty)]);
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
                let (kind, order) = (node.kind, node.order);
                todo.extend(node.readers.iter().map(|&reader| (reader, State::Check)));
                if kind == Kind::Effect && !is_paused_in(nodes, key) {
                    self.queue.borrow_mut().insert((order, key));
                }
            }
        }
    }

    /// Whether `key` is already being brought up to date, without looking past a `contain` wall.
    pub fn is_refreshing(&self, key: Key) -> bool {
        self.refreshing.borrow().iter().rev().take_while(|&&k| k != self.root).any(|&k| k == key)
    }

    pub fn needs_refresh(&self, key: Key) -> bool {
        self.state(key) != State::Clean
    }

    pub fn call_depth(&self) -> usize {
        self.call_depth.get()
    }

    pub fn set_derived_panic(&self, origin: Line) {
        self.last_derived_panic.set(Some(origin));
    }

    pub fn take_derived_panic(&self) -> Option<Line> {
        self.last_derived_panic.take()
    }

    /// Brings something up to date. Returns whether it ran.
    pub fn refresh(&self, root_key: Key) -> bool {
        if self.is_refreshing(root_key) {
            return false;
        }
        match self.state(root_key) {
            State::Clean => return false,
            State::Dirty => return self.refresh_dirty(root_key),
            State::Check => {}
        }
        // Walk `Check` dependencies iteratively so long chains don't overflow the stack.
        struct Frame {
            key: Key,
            sources: Vec<Key>,
            next: usize,
            must_run: bool,
        }
        let base = self.refreshing.borrow().len();
        let _restore = AtEnd(|| self.refreshing.borrow_mut().truncate(base));
        let mut stack: Vec<Frame> = Vec::new();
        let push = |stack: &mut Vec<Frame>, key: Key| {
            self.refreshing.borrow_mut().push(key);
            let sources = self.nodes.borrow().get(key).map_or_default(|n| n.sources.clone());
            stack.push(Frame { key, sources, next: 0, must_run: false });
        };
        push(&mut stack, root_key);
        let mut root_ran = false;
        while let Some(frame) = stack.last_mut() {
            let key = frame.key;
            if self.state(key) == State::Dirty {
                frame.must_run = true;
            }
            if !frame.must_run && frame.next < frame.sources.len() {
                let source = frame.sources[frame.next];
                frame.next += 1;
                if self.is_refreshing(source) {
                    frame.must_run = true;
                    continue;
                }
                match self.state(source) {
                    State::Clean => continue,
                    State::Dirty => {
                        self.refresh_dirty(source);
                        if self.state(key) == State::Dirty {
                            frame.must_run = true;
                        }
                        continue;
                    }
                    State::Check => {
                        push(&mut stack, source);
                        continue;
                    }
                }
            }
            let frame = stack.pop().unwrap();
            // A source that changed a signal may have put an earlier source out of date again,
            // and a source still on the stack counts as out of date too.
            let must_run = frame.must_run
                || frame
                    .sources
                    .iter()
                    .any(|&s| self.state(s) != State::Clean || self.is_refreshing(s));
            self.set_state(key, State::Clean);
            let ran = if must_run {
                self.run(key);
                true
            } else {
                false
            };
            self.refreshing.borrow_mut().pop();
            if stack.is_empty() {
                root_ran = ran;
            }
        }
        root_ran
    }

    fn refresh_dirty(&self, key: Key) -> bool {
        self.refreshing.borrow_mut().push(key);
        let _done = AtEnd(|| {
            self.refreshing.borrow_mut().pop();
        });
        self.set_state(key, State::Clean);
        self.run(key);
        true
    }

    fn run(&self, key: Key) {
        let depth = self.call_depth.get();
        self.call_depth.set(depth + 1);
        let _restore = AtEnd(|| self.call_depth.set(depth));
        self.clear(key);
        let Some((made_at, run)) = self
            .nodes
            .borrow()
            .get(key)
            .and_then(|node| node.run.clone().map(|run| (node.made_at, run)))
        else {
            return;
        };
        let changed = self.busy(|| self.within(Some(key), key, || run()));
        // If `run` removed its own scope, this is the last handle to its closure.
        self.contain(made_at, || drop(run));
        if changed {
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
        // Put a wall on the refresh stack, so cleanups still see the old value of what's changing.
        self.refreshing.borrow_mut().push(self.root);
        let _wall = AtEnd(|| {
            self.refreshing.borrow_mut().pop();
        });
        let prev_origin = self.last_derived_panic.replace(None);
        let _restore_origin = AtEnd(|| self.last_derived_panic.set(prev_origin));
        let f = || self.busy(|| self.within(None, self.root, f));
        let Err(panic) = catch_unwind(AssertUnwindSafe(f)) else { return false };
        let origin = self.last_derived_panic.take().unwrap_or(made_at);
        let msg = message(&*panic);
        drop_safely(panic);
        self.panics.borrow_mut().push(Panic { made_at: origin, message: msg });
        true
    }

    pub fn is_paused(&self, key: Key) -> bool {
        let nodes = self.nodes.borrow();
        is_paused_in(&nodes, key)
    }

    pub fn set_paused(&self, key: Key, paused: bool) {
        let mut nodes = self.nodes.borrow_mut();
        let Some(node) = nodes.get_mut(key) else { return };
        if node.paused == paused {
            return;
        }
        node.paused = paused;
        if paused || is_paused_in(&nodes, key) {
            return;
        }
        // Resuming an unpaused subtree: re-queue any effects that became dirty/check while paused.
        let mut stack = vec![key];
        let mut queue = self.queue.borrow_mut();
        while let Some(cur) = stack.pop() {
            let Some(n) = nodes.get(cur) else { continue };
            if cur != key && n.paused {
                continue;
            }
            if n.kind == Kind::Effect && n.state != State::Clean {
                queue.insert((n.order, cur));
            }
            for owned in n.owned.values() {
                if let Owned::Node(child) = owned {
                    stack.push(*child);
                }
            }
        }
    }

    /// Records a panic caught outside `contain` (such as a component body panic turned into an
    /// error card) and returns its formatted message.
    pub fn record_component_panic(
        &self,
        component: &'static str,
        made_at: Line,
        panic: Box<dyn Any + Send>,
    ) -> String {
        let raw = message(&*panic);
        drop_safely(panic);
        self.panics.borrow_mut().push(Panic { made_at, message: format!("{component}: {raw}") });
        raw
    }

    /// Ancestors of `key` up to `root`, outermost first.
    fn ancestors(&self, key: Key) -> Vec<Key> {
        let nodes = self.nodes.borrow();
        let mut chain = Vec::new();
        let mut cur = nodes.get(key).and_then(|n| n.parent);
        while let Some(parent) = cur {
            if parent == self.root {
                break;
            }
            chain.push(parent);
            cur = nodes.get(parent).and_then(|n| n.parent);
        }
        chain.reverse();
        chain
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
                if !self.exists(key) || self.is_paused(key) {
                    continue;
                }
                // Bring everything this effect belongs to up to date first, outermost first, so an
                // effect that's about to be removed doesn't run once more with old data.
                for anc in self.ancestors(key) {
                    if self.is_paused(anc) {
                        continue;
                    }
                    let info =
                        self.nodes.borrow().get(anc).map(|n| (n.kind, n.state, n.order, n.made_at));
                    let Some((kind, state, anc_order, anc_made_at)) = info else { continue };
                    if state == State::Clean {
                        continue;
                    }
                    match kind {
                        Kind::Effect => {
                            if report.deliveries >= MAX_DELIVERIES {
                                round.insert((order, key));
                                return self.cut_off(report, round);
                            }
                            round.remove(&(anc_order, anc));
                            self.queue.borrow_mut().remove(&(anc_order, anc));
                            let mut ran = false;
                            let panicked = self.contain(anc_made_at, || ran = self.refresh(anc));
                            report.deliveries += usize::from(ran || panicked);
                        }
                        Kind::Derived => {
                            self.contain(anc_made_at, || {
                                self.refresh(anc);
                            });
                        }
                        Kind::Scope | Kind::Signal => {}
                    }
                }
                // Another effect or an ancestor may have removed it.
                let info = self.nodes.borrow().get(key).map(|n| (n.state, n.made_at));
                let Some((state, made_at)) = info else { continue };
                if state == State::Clean {
                    continue;
                }
                if report.deliveries >= MAX_DELIVERIES {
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

/// Returns whether `key` or any of its enclosing ancestors is paused.
fn is_paused_in(nodes: &Nodes, mut key: Key) -> bool {
    while let Some(node) = nodes.get(key) {
        if node.paused {
            return true;
        }
        let Some(parent) = node.parent else { break };
        key = parent;
    }
    false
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
            paused: false,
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

/// A warning emitted in debug builds when a signal or derived value is read directly inside a
/// component's body (where it will not track changes).
#[derive(Debug, Clone)]
pub struct ReadWarning {
    pub component: &'static str,
    pub made_at: &'static Location<'static>,
    pub read_at: &'static Location<'static>,
    pub message: String,
}

/// Runs `f` as the body of component `name`. Direct signal reads inside `f` (outside `ui!`,
/// `derived`, `effect`, or `.peek()`) record a [`ReadWarning`] in debug builds.
pub fn in_component_body<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    rt().in_component(Some(name), f)
}

/// Returns and clears any debug read warnings recorded on this thread.
pub fn take_warnings() -> Vec<ReadWarning> {
    rt().warnings.take()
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
/// A call from inside another `frame()`, an effect, a derived value, a cleanup, a dropped value,
/// a [`Global`](crate::Global)'s first value, or a signal's `with`/`update` closure does nothing.
/// The next call delivers its changes.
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

/// Drops a caught panic payload without letting a panicking `Drop` escape.
pub(crate) fn drop_safely(panic: Box<dyn Any + Send>) {
    let _ = catch_unwind(AssertUnwindSafe(|| drop(panic)));
}

/// Runs a closure at the end of a block, also when the block panics.
struct AtEnd<F: Fn()>(F);

impl<F: Fn()> Drop for AtEnd<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}
