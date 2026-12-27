//! Direct Android logcat logging via `liblog.so` (`__android_log_write`).
//!
//! Avoids `tracing-subscriber` / `sharded-slab` / `thread_local`, which allocate 7 Android
//! `pthread_key_t` TLS slots per mod and quickly exhaust bionic's process-wide 128-key limit when
//! multiple Rust mods are loaded into Beat Saber.

use std::{
    ffi::{CString, c_char, c_int},
    sync::OnceLock,
};

const ANDROID_LOG_INFO: c_int = 4;
const ANDROID_LOG_WARN: c_int = 5;
const ANDROID_LOG_ERROR: c_int = 6;

static TAG: OnceLock<CString> = OnceLock::new();

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// Sets the Android logcat tag for this mod. Call once from `setup`.
pub fn setup_log(tag: &str) {
    let clean = tag.replace('\0', "");
    let _ =
        TAG.set(CString::new(clean).unwrap_or_else(|_| CString::new("reactive_quest").unwrap()));
}

pub fn write_log(prio: c_int, msg: &str) {
    let tag = TAG.get_or_init(|| CString::new("reactive_quest").unwrap()).as_ptr();
    let clean = msg.replace('\0', "");
    if let Ok(text) = CString::new(clean) {
        // SAFETY: `tag` and `text` are valid NUL-terminated C strings.
        unsafe {
            __android_log_write(prio, tag, text.as_ptr());
        }
    }
}

pub fn log_info(msg: &str) {
    write_log(ANDROID_LOG_INFO, msg);
}

pub fn log_warn(msg: &str) {
    write_log(ANDROID_LOG_WARN, msg);
}

pub fn log_error(msg: &str) {
    write_log(ANDROID_LOG_ERROR, msg);
}

macro_rules! rq_info {
    ($($arg:tt)*) => {
        $crate::log::log_info(&format!($($arg)*))
    };
}

macro_rules! rq_warn {
    ($($arg:tt)*) => {
        $crate::log::log_warn(&format!($($arg)*))
    };
}

macro_rules! rq_error {
    ($($arg:tt)*) => {
        $crate::log::log_error(&format!($($arg)*))
    };
}

pub(crate) use {rq_error as error, rq_info as info, rq_warn as warn};
