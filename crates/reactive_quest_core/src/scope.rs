use crate::runtime::{Key, Kind, rt};
use std::{
    marker::PhantomData,
    panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind},
};

/// Owns everything that's made inside it: signals, derived values, effects and more scopes.
///
/// A scope belongs to the scope or effect it was made in, and goes away with it. The handle is only
/// for ending it sooner, so dropping the handle does nothing.
///
/// Like a [`Signal`](crate::Signal), a scope stays on the thread that made it:
///
/// ```compile_fail,E0277
/// let (scope, _) = reactive_quest_core::Scope::new(|| ());
/// std::thread::spawn(move || scope.dispose());
/// ```
#[derive(Debug)]
pub struct Scope {
    key: Key,
    /// A raw pointer, because that's what keeps the handle on its thread.
    thread: PhantomData<*const ()>,
}

impl Scope {
    /// Makes a scope and runs `f` inside it. If `f` panics, the scope is gone again.
    #[track_caller]
    pub fn new<R>(f: impl FnOnce() -> R) -> (Scope, R) {
        let rt = rt();
        let scope = Scope {
            key: rt.add(Kind::Scope, Location::caller(), None, rt.owner()),
            thread: PhantomData,
        };
        match catch_unwind(AssertUnwindSafe(|| scope.run(f))) {
            Ok(result) => (scope, result),
            Err(panic) => {
                scope.dispose();
                resume_unwind(panic)
            }
        }
    }

    /// Runs `f` inside the scope, so that what it makes belongs to it. It follows nothing.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        rt().within(None, self.key, f)
    }

    /// Ends the scope. Everything in it goes away, the newest things first.
    pub fn dispose(self) {
        rt().dispose(self.key);
    }

    /// Pauses effects inside this scope's subtree while keeping signals and state alive.
    pub fn pause(&self) {
        rt().set_paused(self.key, true);
    }

    /// Resumes effects inside this scope's subtree and queues any updates that arrived while
    /// paused so they catch up on the next frame.
    pub fn resume(&self) {
        rt().set_paused(self.key, false);
    }

    /// Returns whether this scope (or any enclosing scope) is currently paused.
    pub fn is_paused(&self) -> bool {
        rt().is_paused(self.key)
    }
}

/// Calls `f` when the scope it's called in ends, or before the effect it's called in runs again.
///
/// `f` can still use everything that was made before this call. It follows nothing, and what it
/// makes stays.
#[track_caller]
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    rt().on_cleanup(Box::new(f));
}

/// Runs `f` without following what it reads.
pub fn untracked<R>(f: impl FnOnce() -> R) -> R {
    let rt = rt();
    rt.in_component(None, || rt.within(None, rt.owner(), f))
}
