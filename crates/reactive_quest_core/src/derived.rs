use crate::{
    effect,
    runtime::{Key, Kind, Line, MAX_DEPTH, drop_safely, message, rt},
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

/// What a run came to: a value, or where a panic came from and its message.
type Outcome<T> = Result<Rc<T>, (Line, String)>;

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
        let prev_origin = rt.take_derived_panic();
        // A panic is kept as a result, because letting it out would stop the readers from being
        // told. The comparison is in here too, because it runs the value's own `eq`.
        let new = catch_unwind(AssertUnwindSafe(|| if_different(Ok(Rc::new(f()))))).unwrap_or_else(
            |panic| {
                let origin = rt.take_derived_panic().unwrap_or(made_at);
                let msg = message(&*panic);
                drop_safely(panic);
                if_different(Err((origin, msg)))
            },
        );
        if let Some(prev) = prev_origin {
            rt.set_derived_panic(prev);
        }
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
        let looped = rt.is_refreshing(self.key);
        let too_deep = !looped && rt.needs_refresh(self.key) && rt.call_depth() >= MAX_DEPTH;
        if !too_deep {
            rt.refresh(self.key);
        }
        // After `refresh`, or a new result would mark whoever is asking for it right now. Before
        // a panic, or they'd never hear that the loop or error is over.
        if follow {
            rt.track(self.key);
        }
        if too_deep {
            rt.set_derived_panic(self.made_at);
            panic!(
                "the derived value made at {} is nested more than {MAX_DEPTH} levels deep",
                self.made_at
            );
        }
        // Cloned, so that nothing is borrowed while `f` runs.
        let last = last.borrow().clone();
        let Some(last) = last.filter(|_| !looped) else {
            rt.set_derived_panic(self.made_at);
            panic!("the derived value made at {} reads itself", self.made_at)
        };
        match last {
            Ok(value) => f(&value),
            // Doesn't go through the panic hook, which has seen this one already.
            Err((origin, message)) => {
                rt.set_derived_panic(origin);
                resume_unwind(Box::new(message))
            }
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
