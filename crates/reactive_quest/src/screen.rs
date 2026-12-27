//! `Screen`: presents a reactive UI (with optional left and right side panels) on Beat Saber's
//! active `FlowCoordinator`, with BSML mod-menu registration, Back button handling, sleep/wake
//! scope pausing, and soft-restart recovery.

use crate::{
    bsml,
    log::{error, info, warn},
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

struct PanelSlot {
    build: Box<dyn Fn() -> AnyView>,
    vc: Option<SafePtr<ViewController>>,
    root: Option<RootId>,
}

impl PanelSlot {
    fn new<V: View>(build: impl Fn() -> V + 'static) -> Self {
        PanelSlot { build: Box::new(move || build().into_any()), vc: None, root: None }
    }

    fn needs_build(&self) -> bool {
        !self.vc.as_ref().is_some_and(|vc| vc.is_awake())
            || !self.root.is_some_and(runtime::is_root_alive)
    }

    fn ensure_vc(&mut self) -> (Gc<ViewController>, bool) {
        if self.needs_build() {
            if let Some(old) = self.root.take() {
                runtime::unmount_root(old);
            }
            let vc = bsml::view_controller();
            self.vc = Some(vc.into_safe_ptr());
            (vc, true)
        } else {
            (self.vc.as_ref().expect("alive vc").as_gc(), false)
        }
    }

    fn finish_present(&mut self, mut vc: Gc<ViewController>, built: bool) -> Game {
        if built {
            let go = vc.get_gameObject()?.into_safe_ptr();
            let rect = vc.get_rectTransform()?.into_safe_ptr();
            let view = (self.build)();
            let root = runtime::mount_root(go, rect, view)?;
            self.root = Some(root);
        } else if let Some(root) = self.root {
            runtime::set_root_active(root, true);
        }
        Ok(())
    }

    fn sleep(&self) {
        if let Some(root) = self.root {
            runtime::set_root_active(root, false);
        }
    }
}

struct ScreenInner {
    title: String,
    main: PanelSlot,
    left: Option<PanelSlot>,
    right: Option<PanelSlot>,
    shown_by: Option<SafePtr<FlowCoordinator>>,
    prev_left: Option<SafePtr<ViewController>>,
    prev_right: Option<SafePtr<ViewController>>,
}

/// A Beat Saber menu screen backed by one to three `HMUI.ViewController`s.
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
                main: PanelSlot::new(build),
                left: None,
                right: None,
                shown_by: None,
                prev_left: None,
                prev_right: None,
            })),
        }
    }

    /// Attaches a left side panel to this screen.
    pub fn left<V: View>(self, build: impl Fn() -> V + 'static) -> Self {
        self.inner.borrow_mut().left = Some(PanelSlot::new(build));
        self
    }

    /// Attaches a right side panel to this screen.
    pub fn right<V: View>(self, build: impl Fn() -> V + 'static) -> Self {
        self.inner.borrow_mut().right = Some(PanelSlot::new(build));
        self
    }

    /// Registers a button in BSML's mod menu that opens this screen.
    pub fn add_to_mod_menu(&self, hint: &str) -> &Self {
        let title = self.inner.borrow().title.clone();
        let screen = self.clone();
        bsml::menu_button(&title, hint, move || screen.open_inner(false));
        self
    }

    /// Presents this screen on the currently active flow coordinator.
    pub fn open(&self) {
        let title = self.inner.borrow().title.clone();
        guard(&title, || self.open_inner(false));
    }

    /// Presents this screen without transition animation (useful for instant switches and tests).
    pub fn open_immediately(&self) {
        let title = self.inner.borrow().title.clone();
        guard(&title, || self.open_inner(true));
    }

    /// Dismisses this screen if it is currently open.
    pub fn close(&self) {
        let title = self.inner.borrow().title.clone();
        guard(&title, || close_screen_inner(&self.inner, false));
    }

    /// Dismisses this screen without transition animation.
    pub fn close_immediately(&self) {
        let title = self.inner.borrow().title.clone();
        guard(&title, || close_screen_inner(&self.inner, true));
    }

    pub fn is_open(&self) -> bool {
        self.inner.borrow().shown_by.as_ref().is_some_and(|f| f.is_awake())
    }

    pub fn title(&self) -> String {
        self.inner.borrow().title.clone()
    }

    fn open_inner(&self, immediately: bool) -> Game {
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

        if self.inner.borrow().shown_by.as_ref().is_some_and(|f| f.is_awake()) {
            return Ok(());
        }

        let (mut vc, main_built, left_vc, right_vc) = {
            let mut inner = self.inner.borrow_mut();
            let (vc, built) = inner.main.ensure_vc();
            let left = inner.left.as_mut().map(PanelSlot::ensure_vc);
            let right = inner.right.as_mut().map(PanelSlot::ensure_vc);
            (vc, built, left, right)
        };

        let mut flow = main.as_gc().YoungestChildFlowCoordinatorOrSelf()?;
        if !immediately && (flow.get_isInTransition()? || vc.get_isInTransition()?) {
            return Ok(());
        }

        // Remember prior side panels so closing this screen restores them cleanly.
        {
            let mut inner = self.inner.borrow_mut();
            inner.prev_left = (!flow._leftScreenViewController.is_null())
                .then(|| flow._leftScreenViewController.into_safe_ptr());
            inner.prev_right = (!flow._rightScreenViewController.is_null())
                .then(|| flow._rightScreenViewController.into_safe_ptr());
        }

        let anim = if immediately { Animation::None } else { Animation::In };
        flow.PresentViewController(vc, Gc::null(), Direction::Horizontal, immediately)?;
        if let Some((lvc, _)) = left_vc {
            flow.SetLeftScreenViewController(lvc, anim.clone())?;
        }
        if let Some((rvc, _)) = right_vc {
            flow.SetRightScreenViewController(rvc, anim.clone())?;
        }

        // Mount (or wake) panels after presentation so their `RectTransform`s are already inside
        // their live `Screen` canvases with exact dimensions and TMP metrics on pass 1.
        {
            let mut inner = self.inner.borrow_mut();
            inner.main.finish_present(vc, main_built)?;
            if let (Some(slot), Some((lvc, lbuilt))) = (inner.left.as_mut(), left_vc) {
                slot.finish_present(lvc, lbuilt)?;
            }
            if let (Some(slot), Some((rvc, rbuilt))) = (inner.right.as_mut(), right_vc) {
                slot.finish_present(rvc, rbuilt)?;
            }
            inner.shown_by = Some(flow.into_safe_ptr());
        }

        OPEN_SCREENS.with_mut(|open| {
            open.retain(|s| !Rc::ptr_eq(s, &self.inner));
            open.push(self.inner.clone());
        });

        let title = self.inner.borrow().title.clone();
        flow.SetTitle(Il2CppString::new(&title), anim)?;
        flow.set_showBackButton(true)?;
        if !flow._screenSystem.is_null() {
            flow._screenSystem.SetBackButton(true, !immediately)?;
        }
        Ok(())
    }
}

fn close_screen_inner(inner_rc: &Rc<RefCell<ScreenInner>>, immediately: bool) -> Game {
    let (vc, flow, has_left, has_right, prev_left, prev_right) = {
        let inner = inner_rc.borrow();
        let Some(vc) = inner.main.vc.clone().filter(|v| v.is_awake()) else { return Ok(()) };
        let Some(flow) = inner.shown_by.clone().filter(|f| f.is_awake()) else { return Ok(()) };
        (
            vc,
            flow,
            inner.left.is_some(),
            inner.right.is_some(),
            inner.prev_left.clone(),
            inner.prev_right.clone(),
        )
    };
    let mut vc_gc = vc.as_gc();
    let mut flow_gc = flow.as_gc();
    if !immediately && (flow_gc.get_isInTransition()? || vc_gc.get_isInTransition()?) {
        return Ok(());
    }

    let anim = if immediately { Animation::None } else { Animation::Out };
    if has_left {
        let restore = prev_left.filter(|v| v.is_awake()).map_or_else(Gc::null, |v| v.as_gc());
        flow_gc.SetLeftScreenViewController(restore, anim.clone())?;
    }
    if has_right {
        let restore = prev_right.filter(|v| v.is_awake()).map_or_else(Gc::null, |v| v.as_gc());
        flow_gc.SetRightScreenViewController(restore, anim.clone())?;
    }

    OPEN_SCREENS.with_mut(|open| open.retain(|s| !Rc::ptr_eq(s, inner_rc)));
    // Check whether another of our screens is still active underneath on the same FlowCoordinator.
    let under_title: Option<String> = OPEN_SCREENS.with(|open| {
        open.iter().rev().find_map(|s| {
            let b = s.borrow();
            let sb = b.shown_by.as_ref()?;
            (sb.is_awake() && ptr::eq(sb.as_gc().get_pointer(), flow_gc.get_pointer()))
                .then(|| b.title.clone())
        })
    });

    flow_gc.set_showBackButton(under_title.is_some())?;
    flow_gc.DismissViewController(vc_gc, Direction::Horizontal, Gc::null(), immediately)?;

    if let Some(title) = under_title {
        flow_gc.SetTitle(Il2CppString::new(&title), anim)?;
        if !flow_gc._screenSystem.is_null() {
            flow_gc._screenSystem.SetBackButton(true, !immediately)?;
        }
    }

    // Sleep all panels (delivering final changes first inside `set_root_active(false)`).
    {
        let mut inner = inner_rc.borrow_mut();
        inner.shown_by = None;
        inner.prev_left = None;
        inner.prev_right = None;
        inner.main.sleep();
        if let Some(left) = &inner.left {
            left.sleep();
        }
        if let Some(right) = &inner.right {
            right.sleep();
        }
    }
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
        guard("back_button", || close_screen_inner(&screen, false));
    } else {
        back_button.original(this);
    }
}
