use crate::{
    effect,
    runtime::{Key, Kind, Line, rt},
    scope::untracked,
};
use std::{
    cell::RefCell,
    marker::PhantomData,
    mem::swap,
    ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Sub, SubAssign},
    panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind},
    rc::Rc,
};

/// A value that everything which reads it follows.
///
/// Call it to read it: `count()`. Change it with [`set`](Self::set), [`update`](Self::update) or
/// `count += 1`.
///
/// A `Signal` is a small handle, and copies of it are the same signal. It stays on the thread that
/// made it:
///
/// ```compile_fail,E0277
/// let count = reactive_quest_core::signal(0);
/// std::thread::spawn(move || count.set(1));
/// ```
pub struct Signal<T: 'static> {
    key: Key,
    made_at: Line,
    /// A raw pointer, because that's what keeps the handle on its thread.
    kind: PhantomData<*const T>,
}

/// Makes a signal.
#[track_caller]
pub fn signal<T: 'static>(value: T) -> Signal<T> {
    let (rt, made_at) = (rt(), Location::caller());
    let key = rt.add(Kind::Signal, made_at, Some(Rc::new(RefCell::new(value))), rt.owner());
    Signal::from_key(key, made_at)
}

impl<T: 'static> Signal<T> {
    /// A copy of the value. `count()` does the same.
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
        self.look(T::clone)
    }

    /// Looks at the value without copying it.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        rt().track(self.key);
        self.look(f)
    }

    /// Changes the value. If the new one is equal, nothing happens.
    #[track_caller]
    pub fn set(&self, mut value: T)
    where
        T: PartialEq,
    {
        // Swapped rather than replaced, so that the old value is dropped after the borrow has ended.
        let changed = self.change(|current| {
            let changed = *current != value;
            if changed {
                swap(current, &mut value);
            }
            changed
        });
        // Drop the old (or unused) value without following what its `Drop` might read, and still
        // tell readers if that `Drop` panics.
        let dropped = catch_unwind(AssertUnwindSafe(|| untracked(|| drop(value))));
        if changed {
            rt().changed(self.key);
        }
        if let Err(panic) = dropped {
            resume_unwind(panic);
        }
    }

    /// Changes the value in place. This always counts as a change.
    #[track_caller]
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        let cell = self.cell();
        let Ok(mut value) = cell.try_borrow_mut() else {
            self.borrow_conflict(&cell);
        };
        // Even if `f` panics halfway, the value may have changed, so tell readers after releasing
        // the borrow. Never tell them if borrowing failed in the first place.
        let result = catch_unwind(AssertUnwindSafe(|| rt().busy(|| f(&mut value))));
        drop(value);
        rt().changed(self.key);
        if let Err(panic) = result {
            resume_unwind(panic);
        }
    }

    /// Calls `f` with each new value, but not with the current one.
    #[track_caller]
    pub fn on_change(&self, f: impl FnMut(T) + 'static)
    where
        T: Clone,
    {
        effect::on_change(*self, f);
    }

    pub(crate) fn from_key(key: Key, made_at: Line) -> Self {
        Signal { key, made_at, kind: PhantomData }
    }

    pub(crate) fn parts(&self) -> (Key, Line) {
        (self.key, self.made_at)
    }

    #[track_caller]
    fn look<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let cell = self.cell();
        let Ok(value) = cell.try_borrow() else {
            panic!("the signal made at {} was read while `update` was changing it", self.made_at)
        };
        rt().busy(|| f(&value))
    }

    #[track_caller]
    fn change<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let cell = self.cell();
        let Ok(mut value) = cell.try_borrow_mut() else {
            self.borrow_conflict(&cell);
        };
        rt().busy(|| f(&mut value))
    }

    #[track_caller]
    fn borrow_conflict(&self, cell: &RefCell<T>) -> ! {
        if cell.try_borrow().is_err() {
            panic!("the signal made at {} was changed while `update` was changing it", self.made_at)
        } else {
            panic!("the signal made at {} was changed while `with` was reading it", self.made_at)
        }
    }

    #[track_caller]
    fn cell(&self) -> Rc<RefCell<T>> {
        rt().value(self.key, "signal", self.made_at)
    }
}

impl Signal<bool> {
    /// Turns `true` into `false` and back.
    #[track_caller]
    pub fn toggle(&self) {
        self.update(|on| *on = !*on);
    }
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Signal<T> {}

/// Whether both are the same signal, whatever its value is.
impl<T> PartialEq for Signal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl<T> Eq for Signal<T> {}

/// Lets `count()` read a value and `"{count}"` show it. Both go through `$with`, which follows it.
macro_rules! reads_like_a_value {
    ($type:ident, $with:ident) => {
        impl<T: Clone + 'static> FnOnce<()> for $type<T> {
            type Output = T;
            extern "rust-call" fn call_once(self, _: ()) -> T {
                self.$with(T::clone)
            }
        }
        impl<T: Clone + 'static> FnMut<()> for $type<T> {
            extern "rust-call" fn call_mut(&mut self, _: ()) -> T {
                self.$with(T::clone)
            }
        }
        impl<T: Clone + 'static> Fn<()> for $type<T> {
            extern "rust-call" fn call(&self, _: ()) -> T {
                self.$with(T::clone)
            }
        }
        impl<T: std::fmt::Display + 'static> std::fmt::Display for $type<T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.$with(|value| value.fmt(f))
            }
        }
        impl<T: std::fmt::Debug + 'static> std::fmt::Debug for $type<T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.$with(|value| value.fmt(f))
            }
        }
    };
}
pub(crate) use reads_like_a_value;
reads_like_a_value!(Signal, with);

/// `count += 1` and friends. They read the old value without following it.
macro_rules! change_with {
    ($($trait:ident $method:ident $base:ident $op:tt;)*) => {$(
        impl<T: Clone + PartialEq + $base<R, Output = T>, R> $trait<R> for Signal<T> {
            #[track_caller]
            fn $method(&mut self, right: R) {
                self.set(self.peek() $op right);
            }
        }
    )*};
}
change_with! {
    AddAssign add_assign Add +;
    SubAssign sub_assign Sub -;
    MulAssign mul_assign Mul *;
    DivAssign div_assign Div /;
}
