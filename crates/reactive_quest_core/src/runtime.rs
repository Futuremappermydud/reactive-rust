//! The table that everything on a thread lives in.

use slotmap::{SlotMap, new_key_type};
use std::{any::Any, cell::RefCell, panic::Location, rc::Rc};

new_key_type! {
    pub(crate) struct Key;
}

/// Where something was made, for messages.
pub(crate) type Line = &'static Location<'static>;

pub(crate) struct Runtime {
    nodes: RefCell<SlotMap<Key, Node>>,
}

struct Node {
    /// A `RefCell<T>`.
    value: Rc<dyn Any>,
}

/// This thread's table, made on first use.
pub(crate) fn rt() -> &'static Runtime {
    thread_local! {
        // Never freed, because a value that's dropped when the thread ends may still use signals.
        static RT: &'static Runtime = Box::leak(Box::new(Runtime::new()));
    }
    RT.with(|rt| *rt)
}

impl Runtime {
    fn new() -> Self {
        Runtime { nodes: RefCell::new(SlotMap::with_key()) }
    }

    pub fn add(&self, value: Rc<dyn Any>) -> Key {
        self.nodes.borrow_mut().insert(Node { value })
    }

    /// The cell a value sits in, so that using the value doesn't borrow the table.
    pub fn value<T: 'static>(&self, key: Key) -> Option<Rc<RefCell<T>>> {
        self.nodes.borrow().get(key)?.value.clone().downcast().ok()
    }
}
