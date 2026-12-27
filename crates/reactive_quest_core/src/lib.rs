//! Signals, and everything that reacts to them.
#![forbid(unsafe_code)]
#![feature(unboxed_closures, fn_traits)]

mod effect;
mod runtime;
mod scope;
mod signal;

pub use effect::effect;
pub use runtime::{FrameReport, Panic, frame, live_count};
pub use scope::untracked;
pub use signal::{Signal, signal};
