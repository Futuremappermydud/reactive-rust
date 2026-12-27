#![allow(dead_code)]
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
};

/// A list that effects write to and tests read. It's `Copy`, so closures can just use it.
pub struct Log<T: 'static>(&'static RefCell<Vec<T>>);
impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Log<T> {}
impl<T> Log<T> {
    pub fn new() -> Self {
        Log(Box::leak(Box::default()))
    }
    pub fn push(&self, value: T) {
        self.0.borrow_mut().push(value)
    }
    pub fn take(&self) -> Vec<T> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

/// Reads a value and ignores it.
pub fn read<T>(_: T) {}

pub fn panic_message(f: impl FnOnce()) -> String {
    let panic = catch_unwind(AssertUnwindSafe(f)).expect_err("it should have panicked");
    panic
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_else(|| panic.downcast_ref::<&str>().unwrap().to_string())
}
