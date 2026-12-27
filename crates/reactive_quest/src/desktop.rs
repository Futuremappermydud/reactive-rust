//! Desktop stand-ins for Quest-only entry points (`init`, `Screen`), so the exact same mod source
//! file compiles and passes `cargo test` on a computer without a headset.

use reactive_quest_core::{AnyView, View};
use std::rc::Rc;

/// Configures logging for the mod (no-op on desktop).
pub fn setup_log(_tag: &str) {}

/// Initializes the reactive UI runtime (no-op on desktop; tests use `reactive_quest::testing`).
pub fn init() {}

/// A menu screen that opens inside Beat Saber (no-op handle on desktop).
#[derive(Clone)]
pub struct Screen {
    title: String,
    #[allow(dead_code)]
    build: Rc<dyn Fn() -> AnyView>,
}

impl Screen {
    pub fn new<V: View>(title: impl Into<String>, build: impl Fn() -> V + 'static) -> Self {
        Screen { title: title.into(), build: Rc::new(move || build().into_any()) }
    }

    pub fn add_to_mod_menu(&self, _hint: &str) -> &Self {
        self
    }

    pub fn open(&self) {}

    pub fn close(&self) {}

    pub fn title(&self) -> &str {
        &self.title
    }
}
