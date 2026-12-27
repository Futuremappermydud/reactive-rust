//! Signals, and everything that reacts to them.
#![forbid(unsafe_code)]
#![feature(unboxed_closures, fn_traits)]

mod derived;
mod effect;
mod global;
mod remote;
mod runtime;
mod scope;
mod signal;

pub use derived::{Derived, derived};
pub use effect::effect;
pub use global::{Global, global};
pub use remote::Remote;
pub use runtime::{
    FrameReport, MAX_DELIVERIES, MAX_ROUNDS, Panic, claim_thread, frame, live_count,
};
pub use scope::{Scope, on_cleanup, untracked};
pub use signal::{Signal, signal};
