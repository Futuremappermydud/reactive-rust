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
mod floating;
#[cfg(target_os = "android")]
mod input;
#[cfg(target_os = "android")]
mod log;
#[cfg(target_os = "android")]
mod mount;
#[cfg(target_os = "android")]
mod runtime;
#[cfg(target_os = "android")]
mod screen;
#[cfg(target_os = "android")]
mod setup_tab;
#[cfg(target_os = "android")]
mod unity;

#[cfg(not(target_os = "android"))]
mod desktop;

mod raw;

#[cfg(target_os = "android")]
pub type RawParent = quest_hook::libil2cpp::Gc<bs_cordl::UnityEngine::RectTransform>;
#[cfg(target_os = "android")]
pub use floating::Floating;
#[cfg(target_os = "android")]
pub use log::{log_error, log_info, log_warn};
#[cfg(target_os = "android")]
pub use mount::{MountHandle, mount};
#[cfg(target_os = "android")]
pub use runtime::{active_root_count, init, setup_log};
#[cfg(target_os = "android")]
pub use screen::Screen;
#[cfg(target_os = "android")]
pub use setup_tab::SetupTab;

#[cfg(not(target_os = "android"))]
pub use desktop::{
    Floating, MountHandle, RawParent, Screen, SetupTab, active_root_count, init, mount, setup_log,
};

pub use raw::Raw;

pub mod prelude {
    pub use crate::{Floating, MountHandle, Raw, Screen, SetupTab, mount};
    pub use reactive_quest_core::prelude::*;
}
