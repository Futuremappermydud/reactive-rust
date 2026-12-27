//! Reactive UI for Beat Saber Quest mods, in pure Rust.
#![cfg_attr(target_os = "android", feature(raw_dylib_elf))]
#![cfg_attr(target_os = "android", allow(incomplete_features))]

pub use reactive_quest_core::*;
pub use reactive_quest_macros::{component, ui};

#[doc(hidden)]
pub use reactive_quest_core as __rq_core;

#[cfg(target_os = "android")]
mod bsml;
#[cfg(target_os = "android")]
mod input;
#[cfg(target_os = "android")]
mod runtime;
#[cfg(target_os = "android")]
mod screen;
#[cfg(target_os = "android")]
mod unity;

#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(target_os = "android")]
pub use runtime::{init, setup_log};
#[cfg(target_os = "android")]
pub use screen::Screen;

#[cfg(not(target_os = "android"))]
pub use desktop::{Screen, init, setup_log};

pub mod prelude {
    pub use crate::Screen;
    pub use reactive_quest_core::prelude::*;
}
