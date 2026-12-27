//! Signals, and everything that reacts to them.
#![forbid(unsafe_code)]
#![feature(unboxed_closures, fn_traits)]

mod runtime;
mod signal;

pub use signal::{Signal, signal};
