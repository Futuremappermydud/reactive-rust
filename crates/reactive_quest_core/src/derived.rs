use crate::{
    effect,
    runtime::{Key, Kind, Line, message, rt},
    signal::reads_like_a_value,
};
use std::{
    cell::RefCell,
    marker::PhantomData,
    panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind},
    rc::Rc,
};

/// A value that's worked out from signals. Call it to read it: `total()`.
///
/// It runs when it's read, and only again once something it read has changed.
///
/// Like a [`Signal`](crate::Signal), it's a small handle that stays on its thread:
///
/// ```compile_fail,E0277
/// let two = reactive_quest_core::derived(|| 2);
/// std::thread::spawn(move || two.get());
/// ```
pub struct Derived<T: 'static> {
    key: Key,
    made_at: Line,
    /// A raw pointer, because that's what keeps the handle on its thread.
    kind: PhantomData<*const T>,
}

/// What a run came to: a value, or the message of a panic.
type Outcome<T> = Result<Rc<T>, String>;

/// Makes a value that's worked out from signals.
///
/// If `f` panics, so does everything that reads the value, until something that `f` read has
/// changed.
#[track_caller]
pub fn derived<T: PartialEq + 'static>(f: impl Fn() -> T + 'static) -> Derived<T> {
    let (rt, made_at) = (rt(), Location::caller());
    let last = Rc::new(RefCell::new(None::<Outcome<T>>));
    let key = rt.add(Kind::Derived, made_at, Some(last.clone()), rt.owner());
    rt.set_run(key, move || {
        // Taken out, so that `f` can't read the value it's working out.
        let old = last.take();
        let if_different = |new: Outcome<T>| (old.as_ref() != Some(&new)).then_some(new);
        // A panic is kept as a result, because letting it out would stop the readers from being
        // told. The comparison is in here too, because it runs the value's own `eq`.
        let new = catch_unwind(AssertUnwindSafe(|| if_different(Ok(Rc::new(f())))))
            .unwrap_or_else(|panic| if_different(Err(message(&*panic))));
        let changed = new.is_some();
        let (current, unused) = if changed { (new, old) } else { (old, new) };
        last.replace(current);
        rt.contain(made_at, || drop(unused));
        changed
    });
    Derived { key, made_at, kind: PhantomData }
}

impl<T: 'static> Derived<T> {
    /// A copy of the value. `total()` does the same.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    /// A copy of the value, without following it.
    #[track_caller]
    pub fn peek(&self) -> T
    where
        T: Clone,
    {
        self.read(false, T::clone)
    }

    /// Looks at the value without copying it.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.read(true, f)
    }

    /// Calls `f` with each new value, but not with the current one.
    #[track_caller]
    pub fn on_change(&self, f: impl FnMut(T) + 'static)
    where
        T: Clone,
    {
        effect::on_change(*self, f);
    }

    #[track_caller]
    fn read<R>(&self, follow: bool, f: impl FnOnce(&T) -> R) -> R {
        let rt = rt();
        let last = rt.value::<Option<Outcome<T>>>(self.key, "derived value", self.made_at);
        rt.refresh(self.key);
        // Cloned, so that nothing is borrowed while `f` runs.
        let last = last.borrow().clone();
        let Some(last) = last else {
            panic!("the derived value made at {} reads itself", self.made_at)
        };
        // After `refresh`, or a new result would mark whoever is asking for it right now. Before
        // a panic, or they'd never hear that it's over.
        if follow {
            rt.track(self.key);
        }
        match last {
            Ok(value) => f(&value),
            // Doesn't go through the panic hook, which has seen this one already.
            Err(message) => resume_unwind(Box::new(message)),
        }
    }
}

impl<T> Clone for Derived<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Derived<T> {}

reads_like_a_value!(Derived, with);
