//! Runtime initialization, mounted root registry, frame hook (`SendPreWillRenderCanvases`),
//! and pointer event dispatch.

use crate::{
    input,
    log::{error, info, warn},
    screen,
    unity::{UnityBackend, UnityNode, UnityNodeKey},
};
use bs_cordl::UnityEngine::{GameObject, Object, RectTransform, Transform};
use quest_hook::{
    hook,
    libil2cpp::{Gc, GcTracked, SafePtr},
};
use reactive_quest_core::{
    AnyView, Length, MountCtx, Scope, Size, View,
    backend::{BackendHost, Host, NodeId, SharedHost},
    claim_thread, frame,
};
use std::{
    cell::{RefCell, UnsafeCell},
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};

pub type Game<T = ()> = quest_hook::libil2cpp::Result<T>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RootId(u64);

struct MountedRoot {
    host: Rc<RefCell<BackendHost<UnityBackend>>>,
    root_go: SafePtr<GameObject>,
    root_rect: SafePtr<RectTransform>,
    scope: Option<Scope>,
    active: bool,
    destroy_root_on_unmount: bool,
}

unsafe extern "C" {
    fn pthread_self() -> usize;
}

static MAIN_PTHREAD: AtomicUsize = AtomicUsize::new(0);

fn mark_main_pthread() {
    let tid = unsafe { pthread_self() };
    if let Err(other) = MAIN_PTHREAD.compare_exchange(0, tid, Ordering::AcqRel, Ordering::Acquire) {
        assert_eq!(other, tid, "reactive_quest used from a non-main thread");
    }
}

fn assert_main_pthread() {
    let tid = unsafe { pthread_self() };
    let main = MAIN_PTHREAD.load(Ordering::Acquire);
    if main == 0 {
        mark_main_pthread();
    } else {
        assert_eq!(main, tid, "reactive_quest used from a non-main thread");
    }
}

/// Main-thread-only static storage that uses zero Android `pthread_key_t` TLS slots (Android
/// bionic caps the whole process at 128 keys, which heavily modded Beat Saber can exhaust).
pub struct MainThread<T> {
    cell: UnsafeCell<Option<RefCell<T>>>,
}

// SAFETY: Every access checks `assert_main_pthread()`, restricting access strictly to Unity's main
// thread, and `RefCell` enforces Rust's aliasing rules at runtime.
unsafe impl<T> Sync for MainThread<T> {}

impl<T: Default> MainThread<T> {
    pub const fn new() -> Self {
        MainThread { cell: UnsafeCell::new(None) }
    }

    fn get_cell(&self) -> &RefCell<T> {
        assert_main_pthread();
        // SAFETY: Single-threaded on the main thread; the write happens once before any shared
        // `&RefCell<T>` is handed out.
        unsafe {
            if (*self.cell.get()).is_none() {
                *self.cell.get() = Some(RefCell::new(T::default()));
            }
            (*self.cell.get()).as_ref().unwrap_unchecked()
        }
    }

    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.get_cell().borrow())
    }

    pub fn with_mut<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.get_cell().borrow_mut())
    }
}

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);
static ROOTS: MainThread<BTreeMap<RootId, MountedRoot>> = MainThread::new();

/// Initializes Android logcat logging for the mod. Call from `setup`.
pub fn setup_log(tag: &str) {
    crate::log::setup_log(tag);
}

/// Initializes `reactive_quest`: claims the Unity main thread and installs the frame, back-button,
/// and pointer-input hooks. Safe to call more than once.
pub fn init() {
    if INITIALIZED.swap(true, Ordering::AcqRel) {
        return;
    }
    if !cfg!(panic = "unwind") {
        warn!(
            "reactive_quest: built without `panic = \"unwind\"`; panics in UI code will end the \
             game instead of being caught"
        );
    }
    mark_main_pthread();
    claim_thread();
    match canvas_frame.install() {
        Ok(_) => info!("reactive_quest: hook Canvas.SendPreWillRenderCanvases installed"),
        Err(e) => error!("reactive_quest: hook Canvas.SendPreWillRenderCanvases failed: {e}"),
    }
    screen::install();
    input::install();
    info!("reactive_quest: initialized");
}

/// Runs our own code inside a hook or callback. Logs panics and game errors instead of letting
/// them cross an FFI boundary.
pub fn guard(what: &str, f: impl FnOnce() -> Game) {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => error!("reactive_quest ({what}): game error: {e:?}"),
        Err(_) => error!("reactive_quest ({what}): panicked"),
    }
}

/// Mounts `view` into an existing Unity `GameObject` / `RectTransform` and registers it with the
/// frame loop. When `destroy_root_on_unmount` is true, `unmount_root` also destroys `root_go`.
pub fn mount_root_with_options(
    root_go: SafePtr<GameObject>,
    root_rect: SafePtr<RectTransform>,
    view: AnyView,
    destroy_root_on_unmount: bool,
) -> Game<RootId> {
    let id = RootId(NEXT_ROOT.fetch_add(1, Ordering::Relaxed));

    let root_tf: Gc<Transform> = root_rect.as_gc().cast().expect("RectTransform is a Transform");
    let backend = UnityBackend::new(id, root_tf.into_safe_ptr());
    let root_node = UnityNode::from_root(root_go.clone(), root_rect.clone());
    let host = Rc::new(RefCell::new(BackendHost::new(backend, root_node)));
    let shared: SharedHost = host.clone();
    let ctx = MountCtx::root(shared);

    let (scope, ()) = Scope::new(|| view.mount(&ctx));
    // Like ReactiveUI's root ViewController attachment, let a single unsized root view fill the
    // screen so `align: Center, justify: Center` centers it within the ViewController.
    let single_root_child = {
        let h = host.borrow();
        let mut children = h.children_of(h.root()).iter().filter(|&&c| !h.is_overlay(c));
        let first = children.next().copied();
        first.filter(|_| children.next().is_none())
    };
    if let Some(child) = single_root_child {
        host.borrow_mut().set_layout(
            child,
            Box::new(|l| {
                if l.width == Length::Auto {
                    l.width = Length::Pct(100.0);
                }
                if l.height == Length::Auto {
                    l.height = Length::Pct(100.0);
                }
            }),
        );
    }
    let viewport = rect_size(&root_rect);
    host.borrow_mut().layout(viewport);

    ROOTS.with_mut(|roots| {
        roots.insert(
            id,
            MountedRoot {
                host,
                root_go,
                root_rect,
                scope: Some(scope),
                active: true,
                destroy_root_on_unmount,
            },
        );
    });
    Ok(id)
}

/// Mounts `view` into a Beat Saber / BSML-owned `GameObject` / `RectTransform` (which is not
/// destroyed when the root unmounts).
pub fn mount_root(
    root_go: SafePtr<GameObject>,
    root_rect: SafePtr<RectTransform>,
    view: AnyView,
) -> Game<RootId> {
    mount_root_with_options(root_go, root_rect, view, false)
}

pub fn set_root_active(id: RootId, active: bool) {
    if !active {
        input::cancel_inactive(Some(id));
        // Section 5.8: deliver any last changes before putting the screen to sleep.
        deliver_frame_and_log();
    }
    let layout_target = ROOTS.with_mut(|roots| {
        let root = roots.get_mut(&id)?;
        root.active = active;
        if let Some(scope) = &root.scope {
            if active {
                scope.resume();
            } else {
                scope.pause();
            }
        }
        active.then(|| (root.host.clone(), root.root_rect.clone()))
    });
    if let Some((host, rect)) = layout_target {
        // Section 5.8: when opening again, catch up in one frame and update layout immediately.
        deliver_frame_and_log();
        if rect.is_awake() {
            let viewport = rect_size(&rect);
            host.borrow_mut().layout(viewport);
        }
    }
}

pub fn unmount_root(id: RootId) {
    let removed = ROOTS.with_mut(|roots| roots.remove(&id));
    if let Some(mut root) = removed {
        if let Some(scope) = root.scope.take() {
            scope.dispose();
        }
        if root.destroy_root_on_unmount
            && root.root_go.is_awake()
            && let Ok(obj) = root.root_go.as_gc().cast::<Object>()
        {
            let _ = Object::Destroy_Object1(obj);
        }
    }
}

pub fn is_root_alive(id: RootId) -> bool {
    ROOTS.with(|roots| roots.get(&id).is_some_and(|r| r.root_go.is_awake()))
}

pub fn active_root_count() -> usize {
    ROOTS.with(|roots| roots.len())
}

fn rect_size(rect: &SafePtr<RectTransform>) -> Size {
    if !rect.is_awake() {
        return Size::new(140.0, 80.0);
    }
    match rect.as_gc().get_rect() {
        Ok(r) if r.m_Width > 0.0 && r.m_Height > 0.0 => Size::new(r.m_Width, r.m_Height),
        _ => Size::new(140.0, 80.0),
    }
}

#[hook("UnityEngine", "Canvas", "SendPreWillRenderCanvases")]
fn canvas_frame() {
    guard("frame", step_frame);
    canvas_frame.original();
}

fn deliver_frame_and_log() {
    let report = frame();
    for p in &report.panics {
        error!("reactive_quest: panic from {}: {}", p.made_at, p.message);
    }
    if report.cut_off {
        error!(
            "reactive_quest: frame cut off after {} rounds / {} deliveries; unsettled: {:?}",
            report.rounds, report.deliveries, report.unsettled
        );
    }
}

fn step_frame() -> Game {
    // 1. Prune any roots whose Unity GameObject was destroyed (e.g. soft restart).
    let dead: Vec<RootId> = ROOTS.with(|roots| {
        roots.iter().filter_map(|(&id, root)| (!root.root_go.is_awake()).then_some(id)).collect()
    });
    for id in dead {
        unmount_root(id);
    }

    // 2. Deliver reactive updates.
    deliver_frame_and_log();

    input::cancel_inactive(None);

    // 3. Recompute layout for active roots whose tree or size changed.
    let active_roots: Vec<_> = ROOTS.with(|roots| {
        roots
            .values()
            .filter(|r| r.active && r.root_go.is_awake())
            .map(|r| (r.host.clone(), r.root_rect.clone()))
            .collect()
    });
    for (host, rect) in active_roots {
        let viewport = rect_size(&rect);
        let mut host = host.borrow_mut();
        host.layout(viewport);
        host.backend.tick();
    }
    Ok(())
}

// --- Pointer event dispatch helpers ---

fn find_node(host: &BackendHost<UnityBackend>, cur: NodeId, key: UnityNodeKey) -> Option<NodeId> {
    if host.backend_node(cur).is_some_and(|n| n.key == key) {
        return Some(cur);
    }
    for &child in host.children_of(cur) {
        if let Some(found) = find_node(host, child, key) {
            return Some(found);
        }
    }
    None
}

fn with_root_host<R>(
    root_id: RootId,
    f: impl FnOnce(&BackendHost<UnityBackend>) -> R,
) -> Option<R> {
    let host =
        ROOTS.with(|roots| roots.get(&root_id).filter(|r| r.active).map(|r| r.host.clone()))?;
    let borrowed = host.try_borrow().ok()?;
    Some(f(&borrowed))
}

pub fn accepts_input(root_id: RootId, key: UnityNodeKey) -> bool {
    with_root_host(root_id, |host| {
        let Some(mut id) = find_node(host, host.root(), key) else {
            return false;
        };
        loop {
            if !host.layout_props(id).is_some_and(|p| p.visible) {
                return false;
            }
            let Some(parent) = host.parent_of(id) else {
                return true;
            };
            id = parent;
        }
    })
    .unwrap_or(false)
}

pub fn dispatch_hover(root_id: RootId, key: UnityNodeKey, inside: bool) {
    let action = with_root_host(root_id, |host| {
        let id = find_node(host, host.root(), key)?;
        if let Some(node) = host.backend_node(id) {
            let pressed = node.inner.borrow().pressed && inside;
            node.set_visual_state(inside, pressed);
        }
        let h = host.handlers(id)?;
        h.on_hover.is_some().then_some(h.on_hover)
    })
    .flatten();
    if let Some(cb) = action {
        cb.call(inside);
    }
}

pub fn dispatch_press(root_id: RootId, key: UnityNodeKey) {
    let action = with_root_host(root_id, |host| {
        let id = find_node(host, host.root(), key)?;
        if let Some(node) = host.backend_node(id) {
            let hovered = node.inner.borrow().hovered;
            node.set_visual_state(hovered, true);
        }
        let h = host.handlers(id)?;
        h.on_press.is_some().then_some(h.on_press)
    })
    .flatten();
    if let Some(cb) = action {
        cb.call(());
    }
}

pub fn dispatch_release(root_id: RootId, key: UnityNodeKey) {
    let action = with_root_host(root_id, |host| {
        let id = find_node(host, host.root(), key)?;
        if let Some(node) = host.backend_node(id) {
            let hovered = node.inner.borrow().hovered;
            node.set_visual_state(hovered, false);
        }
        let h = host.handlers(id)?;
        h.on_release.is_some().then_some(h.on_release)
    })
    .flatten();
    if let Some(cb) = action {
        cb.call(());
    }
}

pub fn dispatch_click(root_id: RootId, key: UnityNodeKey) {
    // Bubble up ancestors to the nearest node with an `on_click` handler.
    let action = with_root_host(root_id, |host| {
        let mut cur = find_node(host, host.root(), key);
        while let Some(id) = cur {
            if let Some(h) = host.handlers(id)
                && h.on_click.is_some()
            {
                return Some(h.on_click);
            }
            cur = host.parent_of(id);
        }
        None
    })
    .flatten();
    if let Some(cb) = action {
        // Feedback failure must never swallow the mod's action.
        guard("click feedback", || {
            let host = ROOTS.with(|roots| roots.get(&root_id).map(|root| root.host.clone()));
            if let Some(host) = host
                && let Ok(mut host) = host.try_borrow_mut()
            {
                host.feedback(reactive_quest_core::Feedback::Click);
            }
            Ok(())
        });
        cb.call(());
    }
}

pub fn has_drag_handler(root_id: RootId, key: UnityNodeKey) -> bool {
    with_root_host(root_id, |host| {
        let mut cur = find_node(host, host.root(), key);
        while let Some(id) = cur {
            if let Some(h) = host.handlers(id)
                && h.on_drag.is_some()
            {
                return true;
            }
            cur = host.parent_of(id);
        }
        false
    })
    .unwrap_or(false)
}

pub fn dispatch_drag(root_id: RootId, key: UnityNodeKey, delta: (f32, f32)) -> bool {
    let action = with_root_host(root_id, |host| {
        let mut cur = find_node(host, host.root(), key);
        while let Some(id) = cur {
            if let Some(h) = host.handlers(id)
                && h.on_drag.is_some()
            {
                return Some(h.on_drag);
            }
            cur = host.parent_of(id);
        }
        None
    })
    .flatten();
    if let Some(cb) = action {
        cb.call(delta);
        true
    } else {
        false
    }
}

pub fn dispatch_scroll(root_id: RootId, key: UnityNodeKey, delta: (f32, f32)) -> bool {
    // Bubble unhandled scroll events up our tree (section 5.7 step 5).
    let action = with_root_host(root_id, |host| {
        let mut cur = find_node(host, host.root(), key);
        while let Some(id) = cur {
            if let Some(h) = host.handlers(id)
                && h.on_scroll.is_some()
            {
                return Some(h.on_scroll);
            }
            cur = host.parent_of(id);
        }
        None
    })
    .flatten();
    if let Some(cb) = action {
        cb.call(delta);
        true
    } else {
        false
    }
}
