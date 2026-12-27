//! Signals, and everything that reacts to them.
#![forbid(unsafe_code)]
#![feature(unboxed_closures, fn_traits)]

mod derived;
mod effect;
mod runtime;
mod scope;
mod signal;

pub use derived::{Derived, derived};
pub use effect::effect;
pub use runtime::{FrameReport, MAX_DELIVERIES, MAX_ROUNDS, Panic, frame, live_count};
pub use scope::{Scope, on_cleanup, untracked};
pub use signal::{Signal, signal};
