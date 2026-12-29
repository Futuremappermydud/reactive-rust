//! Pointer input routing via Flamingo hooks on `EventTrigger.Execute` and `UI.Button.Press`.

use crate::{
    log::{error, info},
    runtime::{self, Game, MainThread, RootId, guard},
    unity::UnityNodeKey,
};
use bs_cordl::UnityEngine::{
    EventSystems::{
        BaseEventData, EventTrigger, EventTriggerType, ExecuteEvents, PointerEventData,
    },
    GameObject,
    UI::Button as UButton,
};
use quest_hook::{hook, libil2cpp::Gc};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
struct TriggerTarget {
    root: RootId,
    key: UnityNodeKey,
    is_button: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ButtonTarget {
    root: RootId,
    key: UnityNodeKey,
}

// Unity's screen delta can be in world units on VR controllers. Track hit
// positions in the dragged control's local coordinates, independently per hand.
type DragPositions = BTreeMap<(usize, i32), (f32, f32)>;
static DRAGS: MainThread<DragPositions> = MainThread::new();
static TRIGGERS: MainThread<BTreeMap<usize, TriggerTarget>> = MainThread::new();
static BUTTONS: MainThread<BTreeMap<usize, ButtonTarget>> = MainThread::new();
static HOVERED: MainThread<Option<(usize, TriggerTarget)>> = MainThread::new();
static PRESSED: MainThread<Option<(usize, TriggerTarget)>> = MainThread::new();

pub fn install() {
    match execute.install() {
        Ok(_) => info!("reactive_quest: hook EventTrigger.Execute installed"),
        Err(e) => error!("reactive_quest: hook EventTrigger.Execute failed: {e}"),
    }
    match button_press.install() {
        Ok(_) => info!("reactive_quest: hook UI.Button.Press installed"),
        Err(e) => error!("reactive_quest: hook UI.Button.Press failed: {e}"),
    }
}

pub fn register_trigger(ptr: usize, root: RootId, key: UnityNodeKey, is_button: bool) {
    TRIGGERS.with_mut(|m| m.insert(ptr, TriggerTarget { root, key, is_button }));
}

pub fn unregister_trigger(ptr: usize) {
    // During destruction the host is already mutably borrowed and handlers are gone.
    PRESSED.with_mut(|p| {
        if p.is_some_and(|(k, _)| k == ptr) {
            *p = None;
        }
    });
    HOVERED.with_mut(|h| {
        if h.is_some_and(|(k, _)| k == ptr) {
            *h = None;
        }
    });
    DRAGS.with_mut(|m| m.retain(|(trigger, _), _| *trigger != ptr));
    TRIGGERS.with_mut(|m| m.remove(&ptr));
}

pub fn register_button(ptr: usize, root: RootId, key: UnityNodeKey) {
    BUTTONS.with_mut(|m| m.insert(ptr, ButtonTarget { root, key }));
}

pub fn unregister_button(ptr: usize) {
    BUTTONS.with_mut(|m| m.remove(&ptr));
}

/// Run after backend writes release their mutable borrows. Hiding an ancestor also
/// cancels the interaction. Flush before pausing a root so state is current on resume.
pub fn cancel_inactive(closing: Option<RootId>) {
    for (ptr, target) in [PRESSED.with(|p| *p), HOVERED.with(|h| *h)].into_iter().flatten() {
        if closing == Some(target.root) || !runtime::accepts_input(target.root, target.key) {
            clear_if_active(ptr);
        }
    }
}

fn clear_if_active(ptr: usize) {
    let was_pressed = PRESSED.with_mut(|p| {
        if p.is_some_and(|(k, _)| k == ptr) { p.take().map(|(_, t)| t) } else { None }
    });
    if let Some(target) = was_pressed {
        runtime::dispatch_release(target.root, target.key);
    }
    let was_hovered = HOVERED.with_mut(|h| {
        if h.is_some_and(|(k, _)| k == ptr) { h.take().map(|(_, t)| t) } else { None }
    });
    if let Some(target) = was_hovered {
        runtime::dispatch_hover(target.root, target.key, false);
    }
}

#[hook("UnityEngine.EventSystems", "EventTrigger", "Execute")]
fn execute(this: &mut EventTrigger, id: EventTriggerType, event: Gc<BaseEventData>) {
    let ptr = (this as *const EventTrigger) as usize;
    let target = TRIGGERS.with(|m| m.get(&ptr).copied());
    if let Some(target) = target {
        guard("pointer", || handle_trigger(this, ptr, target, &id, event));
        return;
    }
    execute.original(this, id, event);
}

fn parent_game_object(trigger: &mut EventTrigger) -> Game<Option<Gc<GameObject>>> {
    let mut tf = trigger.get_transform()?;
    if tf.is_null() {
        return Ok(None);
    }
    let mut parent = tf.get_parent()?;
    if parent.is_null() {
        return Ok(None);
    }
    let go = parent.get_gameObject()?;
    Ok((!go.is_null()).then_some(go))
}

fn drag_position(
    trigger: &mut EventTrigger,
    pe: &mut PointerEventData,
) -> Game<Option<(f32, f32)>> {
    let hit = pe.get_pointerCurrentRaycast()?;
    if hit.m_GameObject.is_null() {
        return Ok(None);
    }
    let mut transform = trigger.get_transform()?;
    if transform.is_null() {
        return Ok(None);
    }
    let local = transform.InverseTransformPoint_Vector3_0(hit.worldPosition)?;
    Ok((local.x.is_finite() && local.y.is_finite()).then_some((local.x, local.y)))
}

fn handle_trigger(
    trigger: &mut EventTrigger,
    ptr: usize,
    target: TriggerTarget,
    id: &EventTriggerType,
    event: Gc<BaseEventData>,
) -> Game {
    match id {
        EventTriggerType::PointerEnter => {
            HOVERED.with_mut(|h| *h = Some((ptr, target)));
            runtime::dispatch_hover(target.root, target.key, true);
        }
        EventTriggerType::PointerExit => {
            HOVERED.with_mut(|h| {
                if h.is_some_and(|(k, _)| k == ptr) {
                    *h = None;
                }
            });
            runtime::dispatch_hover(target.root, target.key, false);
        }
        EventTriggerType::PointerDown => {
            PRESSED.with_mut(|p| *p = Some((ptr, target)));
            runtime::dispatch_press(target.root, target.key);
        }
        EventTriggerType::PointerUp => {
            if !event.is_null()
                && let Ok(mut pe) = event.cast::<PointerEventData>()
                && !pe.is_null()
            {
                let key = (ptr, pe.get_pointerId()?);
                DRAGS.with_mut(|m| m.remove(&key));
            }
            PRESSED.with_mut(|p| {
                if p.is_some_and(|(k, _)| k == ptr) {
                    *p = None;
                }
            });
            runtime::dispatch_release(target.root, target.key);
        }
        EventTriggerType::PointerClick => {
            // `Button` / `PrimaryButton` clicks arrive via `UI.Button.Press` so both VR
            // controllers and automated button presses go through one path without double-firing.
            if !target.is_button && runtime::accepts_input(target.root, target.key) {
                runtime::dispatch_click(target.root, target.key);
            }
        }
        EventTriggerType::InitializePotentialDrag => {
            if runtime::has_drag_handler(target.root, target.key) {
                if !event.is_null()
                    && let Ok(mut pe) = event.cast::<PointerEventData>()
                    && !pe.is_null()
                {
                    let key = (ptr, pe.get_pointerId()?);
                    DRAGS.with_mut(|m| m.remove(&key));
                    if let Some(pos) = drag_position(trigger, &mut pe)? {
                        DRAGS.with_mut(|m| m.insert(key, pos));
                    }
                }
            } else if !event.is_null()
                && let Some(parent_go) = parent_game_object(trigger)?
            {
                let h = ExecuteEvents::get_initializePotentialDrag()?;
                let _ = ExecuteEvents::ExecuteHierarchy(parent_go, event, h)?;
            }
        }
        EventTriggerType::BeginDrag => {
            if !runtime::has_drag_handler(target.root, target.key)
                && !event.is_null()
                && let Some(parent_go) = parent_game_object(trigger)?
            {
                let h = ExecuteEvents::get_beginDragHandler()?;
                let _ = ExecuteEvents::ExecuteHierarchy(parent_go, event, h)?;
            }
        }
        EventTriggerType::Drag => {
            if runtime::has_drag_handler(target.root, target.key) {
                if !event.is_null()
                    && let Ok(mut pe) = event.cast::<PointerEventData>()
                    && !pe.is_null()
                {
                    let key = (ptr, pe.get_pointerId()?);
                    if let Some((x, y)) = drag_position(trigger, &mut pe)? {
                        if let Some((old_x, old_y)) = DRAGS.with_mut(|m| m.insert(key, (x, y))) {
                            runtime::dispatch_drag(target.root, target.key, (x - old_x, y - old_y));
                        }
                    } else {
                        DRAGS.with_mut(|m| m.remove(&key));
                    }
                }
            } else if !event.is_null()
                && let Some(parent_go) = parent_game_object(trigger)?
            {
                let h = ExecuteEvents::get_dragHandler()?;
                let _ = ExecuteEvents::ExecuteHierarchy(parent_go, event, h)?;
            }
        }
        EventTriggerType::EndDrag => {
            if !event.is_null()
                && let Ok(mut pe) = event.cast::<PointerEventData>()
                && !pe.is_null()
            {
                let key = (ptr, pe.get_pointerId()?);
                DRAGS.with_mut(|m| m.remove(&key));
            }
            if !runtime::has_drag_handler(target.root, target.key)
                && !event.is_null()
                && let Some(parent_go) = parent_game_object(trigger)?
            {
                let h = ExecuteEvents::get_endDragHandler()?;
                let _ = ExecuteEvents::ExecuteHierarchy(parent_go, event, h)?;
            }
        }
        EventTriggerType::Scroll => {
            let mut handled = false;
            if !event.is_null()
                && let Ok(mut pe) = event.cast::<PointerEventData>()
                && !pe.is_null()
            {
                let scroll = pe.get_scrollDelta()?;
                handled = runtime::dispatch_scroll(target.root, target.key, (scroll.x, scroll.y));
            }
            if !handled
                && !event.is_null()
                && let Some(parent_go) = parent_game_object(trigger)?
            {
                let h = ExecuteEvents::get_scrollHandler()?;
                let _ = ExecuteEvents::ExecuteHierarchy(parent_go, event, h)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[hook("UnityEngine.UI", "Button", "Press")]
fn button_press(this: &mut UButton) {
    let ptr = (this as *const UButton) as usize;
    let target = BUTTONS.with(|m| m.get(&ptr).copied());
    if let Some(target) = target {
        guard("button_press", || {
            if runtime::accepts_input(target.root, target.key) {
                runtime::dispatch_click(target.root, target.key);
            }
            Ok(())
        });
        return;
    }
    button_press.original(this);
}
