use crate::{
    remote::Remote,
    runtime::{Line, rt},
    signal::{Signal, reads_like_a_value},
};
use std::{
    cell::RefCell,
    panic::Location,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// A signal that the whole mod shares. It's made the first time it's used, and never goes away.
///
/// ```
/// use reactive_quest_core::{Global, global};
///
/// static SPEED: Global<f32> = global(|| 1.0);
///
/// assert_eq!(SPEED(), 1.0);
/// SPEED.set(1.5);
/// assert_eq!(SPEED(), 1.5);
/// ```
///
/// With `const` instead of `static`, every use would get a value of its own, so changing one
/// doesn't compile:
///
/// ```compile_fail,E0716
/// const SPEED: reactive_quest_core::Global<f32> = reactive_quest_core::global(|| 1.0);
/// SPEED.set(2.0);
/// ```
///
/// Every thread can see a `static`, but signals only work on the main thread. Use
/// [`remote`](Self::remote) to change the value from another one.
pub struct Global<T: 'static> {
    init: fn() -> T,
    made_at: Line,
    /// What a thread finds the signal by. A number rather than the signal itself, because each
    /// thread has its own until [`claim_thread`](crate::claim_thread) picks one.
    id: OnceLock<usize>,
}

/// Makes a signal for a `static`. `init` gives it its first value.
#[track_caller]
pub const fn global<T: 'static>(init: fn() -> T) -> Global<T> {
    Global { init, made_at: Location::caller(), id: OnceLock::new() }
}

/// A `static` is never dropped. A `const` is, after every use.
impl<T> Drop for Global<T> {
    fn drop(&mut self) {
        if let Some(&id) = self.id.get() {
            rt().remove_global(id);
            if !std::thread::panicking() {
                panic!(
                    "the global made at {} is a `const`, so every use gets a value of its own. \
                     Make it a `static`",
                    self.made_at
                );
            }
        }
    }
}

impl<T: 'static> Global<T> {
    /// The signal itself, for whatever takes one.
    #[track_caller]
    pub fn signal(&'static self) -> Signal<T> {
        self.find()
    }

    /// A copy of the value. `SPEED()` does the same.
    #[track_caller]
    pub fn get(&'static self) -> T
    where
        T: Clone,
    {
        self.find().get()
    }

    /// A copy of the value, without following it.
    #[track_caller]
    pub fn peek(&'static self) -> T
    where
        T: Clone,
    {
        self.find().peek()
    }

    /// Looks at the value without copying it.
    #[track_caller]
    pub fn with<R>(&'static self, f: impl FnOnce(&T) -> R) -> R {
        self.find().with(f)
    }

    /// Changes the value. If the new one is equal, nothing happens.
    #[track_caller]
    pub fn set(&'static self, value: T)
    where
        T: PartialEq,
    {
        self.find().set(value);
    }

    /// Changes the value in place. This always counts as a change.
    #[track_caller]
    pub fn update(&'static self, f: impl FnOnce(&mut T)) {
        self.find().update(f);
    }

    /// Calls `f` with each new value, but not with the current one.
    #[track_caller]
    pub fn on_change(&'static self, f: impl FnMut(T) + 'static)
    where
        T: Clone,
    {
        self.find().on_change(f);
    }

    /// A handle that changes the value from any thread. Get it on the main thread.
    #[track_caller]
    pub fn remote(&'static self) -> Remote<T> {
        self.find().remote()
    }

    #[track_caller]
    fn find(&self) -> Signal<T> {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let id = *self.id.get_or_init(|| NEXT_ID.fetch_add(1, Ordering::Relaxed));
        let init = || Rc::new(RefCell::new((self.init)())) as _;
        Signal::from_key(rt().global(id, self.made_at, init), self.made_at)
    }

    /// `with` for any `&self`, because the traits behind `SPEED()` and `"{SPEED}"` can't ask for a
    /// `&'static` one.
    #[track_caller]
    fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.find().with(f)
    }
}

reads_like_a_value!(Global, read);
