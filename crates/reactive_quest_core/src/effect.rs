use crate::{
    runtime::{Kind, rt},
    scope::untracked,
};
use std::{cell::RefCell, mem::take, panic::Location};

/// Runs `f` now, and again in the next frame whenever something it read has changed.
#[track_caller]
pub fn effect(f: impl FnMut() + 'static) {
    let (rt, f) = (rt(), RefCell::new(f));
    let key = rt.add(Kind::Effect, Location::caller(), None, rt.owner());
    rt.set_run(key, move || {
        (f.borrow_mut())();
        false
    });
    rt.refresh(key);
}

/// An effect for the `on_change` methods: `f` gets each new value, but not the first one, and what
/// `f` reads doesn't start it again.
#[track_caller]
pub(crate) fn on_change<T>(read: impl Fn() -> T + 'static, mut f: impl FnMut(T) + 'static) {
    let mut first = true;
    effect(move || {
        let value = read();
        if !take(&mut first) {
            untracked(|| f(value));
        }
    });
}
