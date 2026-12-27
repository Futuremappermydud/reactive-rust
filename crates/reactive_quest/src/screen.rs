//! `Screen`: presents a reactive UI on Beat Saber's active `FlowCoordinator`, with BSML mod-menu
//! registration, Back button handling, and soft-restart recovery.

use crate::{
    bsml,
    runtime::{self, Game, MainThread, RootId, guard},
};
use bs_cordl::HMUI::{
    FlowCoordinator, ViewController, ViewController_AnimationDirection as Direction,
    ViewController_AnimationType as Animation,
};
use quest_hook::{
    hook,
    libil2cpp::{Gc, GcTracked, Il2CppString, SafePtr},
};
use reactive_quest_core::{AnyView, View};
use std::{cell::RefCell, ptr, rc::Rc};
use tracing::{error, info, warn};

struct ScreenInner {
    title: String,
    build: Box<dyn Fn() -> AnyView>,
    vc: Option<SafePtr<ViewController>>,
    root: Option<RootId>,
    shown_by: Option<SafePtr<FlowCoordinator>>,
}

/// A Beat Saber menu screen backed by an `HMUI.ViewController`.
#[derive(Clone)]
pub struct Screen {
    inner: Rc<RefCell<ScreenInner>>,
}

static OPEN_SCREENS: MainThread<Vec<Rc<RefCell<ScreenInner>>>> = MainThread::new();

pub fn install() {
    match back_button.install() {
        Ok(_) => info!("reactive_quest: hook HandleScreenSystemBackButtonWasPressed installed"),
        Err(e) => {
            error!("reactive_quest: hook HandleScreenSystemBackButtonWasPressed failed: {e}")
        }
    }
}

impl Screen {
    pub fn new<V: View>(title: impl Into<String>, build: impl Fn() -> V + 'static) -> Self {
        Screen {
            inner: Rc::new(RefCell::new(ScreenInner {
                title: title.into(),
                build: Box::new(move || build().into_any()),
                vc: None,
                root: None,
                shown_by: None,
            })),
        }
    }

    /// Registers a button in BSML's mod menu that opens this screen.
    pub fn add_to_mod_menu(&self, hint: &str) -> &Self {
        let title = self.inner.borrow().title.clone();
        let screen = self.clone();
        bsml::menu_button(&title, hint, move || screen.open_inner());
        self
    }

    /// Presents this screen on the currently active flow coordinator.
    pub fn open(&self) {
        let title = self.inner.borrow().title.clone();
        guard(&title, || self.open_inner());
    }

    /// Dismisses this screen if it is currently open.
    pub fn close(&self) {
        let title = self.inner.borrow().title.clone();
        guard(&title, || self.close_inner());
    }

    pub fn title(&self) -> String {
        self.inner.borrow().title.clone()
    }

    fn open_inner(&self) -> Game {
        let main = bsml::main_flow_coordinator();
        if main.is_null() {
            warn!("Screen::open: main flow coordinator is not available yet");
            return Ok(());
        }
        let main = main.into_safe_ptr();
        if !main.is_awake() {
            warn!("Screen::open: main flow coordinator is not awake");
            return Ok(());
        }

        // Check if already shown.
        if self.inner.borrow().shown_by.as_ref().is_some_and(|f| f.is_awake()) {
            return Ok(());
        }

        // Ensure a live `ViewController` exists before presenting; mount the reactive tree right
        // after `PresentViewController` so `vc` is already parented to `MainScreen`'s `Canvas`
        // (giving exact `RectTransform` dimensions and accurate TMP text metrics on pass 1).
        let needs_build = {
            let inner = self.inner.borrow();
            !inner.vc.as_ref().is_some_and(|vc| vc.is_awake())
                || !inner.root.is_some_and(runtime::is_root_alive)
        };
        if needs_build {
            let old_root = self.inner.borrow_mut().root.take();
            if let Some(old) = old_root {
                runtime::unmount_root(old);
            }
            let vc = bsml::view_controller();
            self.inner.borrow_mut().vc = Some(vc.into_safe_ptr());
        }

        let mut vc = self.inner.borrow().vc.as_ref().expect("just built").as_gc();
        let mut flow = main.as_gc().YoungestChildFlowCoordinatorOrSelf()?;
        if flow.get_isInTransition()? || vc.get_isInTransition()? {
            return Ok(());
        }

        flow.PresentViewController(vc, Gc::null(), Direction::Horizontal, false)?;
        if needs_build {
            let go = vc.get_gameObject()?.into_safe_ptr();
            let rect = vc.get_rectTransform()?.into_safe_ptr();
            let view = (self.inner.borrow().build)();
            let root = runtime::mount_root(go, rect, view)?;
            self.inner.borrow_mut().root = Some(root);
        } else if let Some(root) = self.inner.borrow().root {
            runtime::set_root_active(root, true);
        }
        let title = self.inner.borrow().title.clone();
        self.inner.borrow_mut().shown_by = Some(flow.into_safe_ptr());
        OPEN_SCREENS.with_mut(|open| {
            open.retain(|s| !Rc::ptr_eq(s, &self.inner));
            open.push(self.inner.clone());
        });

        // BSML's hook clears title and back button while presenting, so set both afterwards, and
        // call `_screenSystem.SetBackButton(true, true)` directly (milestone 1 finding).
        flow.SetTitle(Il2CppString::new(&title), Animation::In)?;
        flow.set_showBackButton(true)?;
        if !flow._screenSystem.is_null() {
            flow._screenSystem.SetBackButton(true, true)?;
        }
        Ok(())
    }

    fn close_inner(&self) -> Game {
        close_screen_inner(&self.inner)
    }
}

fn close_screen_inner(inner_rc: &Rc<RefCell<ScreenInner>>) -> Game {
    let (vc, flow, root) = {
        let inner = inner_rc.borrow();
        let Some(vc) = inner.vc.clone().filter(|v| v.is_awake()) else { return Ok(()) };
        let Some(flow) = inner.shown_by.clone().filter(|f| f.is_awake()) else { return Ok(()) };
        (vc, flow, inner.root)
    };
    let mut vc_gc = vc.as_gc();
    let mut flow_gc = flow.as_gc();
    if flow_gc.get_isInTransition()? || vc_gc.get_isInTransition()? {
        return Ok(());
    }
    flow_gc.set_showBackButton(false)?;
    flow_gc.DismissViewController(vc_gc, Direction::Horizontal, Gc::null(), false)?;
    inner_rc.borrow_mut().shown_by = None;
    if let Some(root) = root {
        runtime::set_root_active(root, false);
    }
    OPEN_SCREENS.with_mut(|open| open.retain(|s| !Rc::ptr_eq(s, inner_rc)));
    Ok(())
}

#[hook("HMUI", "FlowCoordinator", "HandleScreenSystemBackButtonWasPressed")]
fn back_button(this: &mut FlowCoordinator) {
    let matched = OPEN_SCREENS.with(|open| {
        open.iter().rev().find_map(|s| {
            let shown_by = s.borrow().shown_by.clone()?;
            (shown_by.is_awake() && ptr::eq(shown_by.as_gc().get_pointer(), this))
                .then(|| s.clone())
        })
    });
    if let Some(screen) = matched {
        guard("back_button", || close_screen_inner(&screen));
    } else {
        back_button.original(this);
    }
}
