//! Desktop stand-ins for Quest-only entry points (`init`, `Screen`, `Floating`, `SetupTab`,
//! `mount`, `MountHandle`), so the exact same mod source file compiles and passes `cargo test` on
//! a computer without a headset.

use reactive_quest_core::{AnyView, View};
use std::{cell::Cell, rc::Rc};

/// Parent handle passed to [`Raw`](crate::Raw) on desktop.
pub type RawParent = ();

/// Configures logging for the mod (no-op on desktop).
pub fn setup_log(_tag: &str) {}

/// Initializes the reactive UI runtime (no-op on desktop; tests use `reactive_quest::testing`).
pub fn init() {}

/// Number of active mounted roots (always 0 on desktop; tests use `reactive_quest::testing`).
pub fn active_root_count() -> usize {
    0
}

/// Handle returned by [`mount`] and [`Floating::show`]. Dropping it does nothing.
#[derive(Clone)]
pub struct MountHandle {
    alive: Rc<Cell<bool>>,
}

impl MountHandle {
    pub fn unmount(&self) {
        self.alive.set(false);
    }

    pub fn is_alive(&self) -> bool {
        self.alive.get()
    }
}

/// Mounts a reactive UI inside an existing object (no-op stand-in on desktop).
pub fn mount<T, V: View>(_parent: T, _build: impl FnOnce() -> V) -> MountHandle {
    MountHandle { alive: Rc::new(Cell::new(true)) }
}

/// A menu screen that opens inside Beat Saber (stand-in on desktop).
#[derive(Clone)]
pub struct Screen {
    title: String,
    #[allow(dead_code)]
    build: Rc<dyn Fn() -> AnyView>,
    #[allow(dead_code)]
    left: Option<Rc<dyn Fn() -> AnyView>>,
    #[allow(dead_code)]
    right: Option<Rc<dyn Fn() -> AnyView>>,
    open: Rc<Cell<bool>>,
}

impl Screen {
    pub fn new<V: View>(title: impl Into<String>, build: impl Fn() -> V + 'static) -> Self {
        Screen {
            title: title.into(),
            build: Rc::new(move || build().into_any()),
            left: None,
            right: None,
            open: Rc::new(Cell::new(false)),
        }
    }

    pub fn left<V: View>(mut self, build: impl Fn() -> V + 'static) -> Self {
        self.left = Some(Rc::new(move || build().into_any()));
        self
    }

    pub fn right<V: View>(mut self, build: impl Fn() -> V + 'static) -> Self {
        self.right = Some(Rc::new(move || build().into_any()));
        self
    }

    pub fn add_to_mod_menu(&self, _hint: &str) -> &Self {
        self
    }

    pub fn open(&self) {
        self.open.set(true);
    }

    pub fn open_immediately(&self) {
        self.open.set(true);
    }

    pub fn close(&self) {
        self.open.set(false);
    }

    pub fn close_immediately(&self) {
        self.open.set(false);
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

/// A floating reactive UI panel in world space (stand-in on desktop).
pub struct Floating {
    #[allow(dead_code)]
    width: f32,
    #[allow(dead_code)]
    height: f32,
    position: (f32, f32, f32),
    euler: (f32, f32, f32),
    radius: f32,
    #[allow(dead_code)]
    build: Rc<dyn Fn() -> AnyView>,
}

impl Floating {
    pub fn new<V: View>(width: f32, height: f32, build: impl Fn() -> V + 'static) -> Self {
        Floating {
            width,
            height,
            position: (0.0, 1.5, 2.0),
            euler: (0.0, 0.0, 0.0),
            radius: 140.0,
            build: Rc::new(move || build().into_any()),
        }
    }

    pub fn at(mut self, x: f32, y: f32, z: f32) -> Self {
        self.position = (x, y, z);
        self
    }

    pub fn rotation(mut self, x: f32, y: f32, z: f32) -> Self {
        self.euler = (x, y, z);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn show(&self) -> MountHandle {
        MountHandle { alive: Rc::new(Cell::new(true)) }
    }
}

/// A tab registered in BSML's Gameplay Setup menu (stand-in on desktop).
#[derive(Clone)]
pub struct SetupTab {
    name: String,
    #[allow(dead_code)]
    build: Rc<dyn Fn() -> AnyView>,
}

impl SetupTab {
    pub fn new<V: View>(name: impl Into<String>, build: impl Fn() -> V + 'static) -> Self {
        SetupTab { name: name.into(), build: Rc::new(move || build().into_any()) }
    }

    pub fn add(&self) -> &Self {
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}
