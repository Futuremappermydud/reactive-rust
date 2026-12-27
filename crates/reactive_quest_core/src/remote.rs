use crate::{
    runtime::{Inbox, Key, Line, rt},
    signal::Signal,
};
use std::{marker::PhantomData, sync::Arc};

/// Changes a signal from any thread.
///
/// The change arrives with the next [`frame`](crate::frame). If the signal is gone by then, nothing
/// happens.
pub struct Remote<T: 'static> {
    key: Key,
    made_at: Line,
    inbox: Arc<Inbox>,
    kind: PhantomData<fn(T)>,
}

impl<T: 'static> Signal<T> {
    /// A handle that changes the signal from any thread.
    #[track_caller]
    pub fn remote(&self) -> Remote<T> {
        let (key, made_at) = self.parts();
        Remote { key, made_at, inbox: rt().inbox(), kind: PhantomData }
    }
}

impl<T: 'static> Remote<T> {
    /// Changes the value. If the new one is equal by the time it arrives, nothing happens.
    pub fn set(&self, value: T)
    where
        T: PartialEq + Send,
    {
        self.send(move |signal| signal.set(value));
    }

    /// Changes the value in place. This always counts as a change.
    pub fn update(&self, f: impl FnOnce(&mut T) + Send + 'static) {
        self.send(move |signal| signal.update(f));
    }

    fn send(&self, change: impl FnOnce(Signal<T>) + Send + 'static) {
        let (key, made_at) = (self.key, self.made_at);
        self.inbox.send(made_at, move || {
            if rt().exists(key) {
                change(Signal::from_key(key, made_at));
            }
        });
    }
}

impl<T> Clone for Remote<T> {
    fn clone(&self) -> Self {
        Remote {
            key: self.key,
            made_at: self.made_at,
            inbox: self.inbox.clone(),
            kind: PhantomData,
        }
    }
}
