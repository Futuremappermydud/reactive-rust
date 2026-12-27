//! Pointer events, three ways at once. Each way logs them and still runs the original, so the ways
//! don't hide each other.
use crate::{Game, guard, installed, view};
use bs_cordl::UnityEngine::EventSystems::{
    BaseEventData, EventTrigger, EventTriggerType, PointerEventData,
};
use quest_hook::{
    hook,
    libil2cpp::{Gc, Type, WrapRaw, raw::VirtualInvokeData},
};
use std::{ffi::c_void, mem::transmute, ptr, sync::OnceLock};
use tracing::{info, warn};

pub fn install() {
    installed("Execute", execute.install());
    install_methods();
}

// Way 1: hook `Execute`, which every event goes through.
#[hook("UnityEngine.EventSystems", "EventTrigger", "Execute")]
fn execute(this: &mut EventTrigger, id: EventTriggerType, event: Gc<BaseEventData>) {
    if view::owns(this) {
        let what = name(&id);
        guard("execute", || log("execute", what, this, event))
    }
    execute.original(this, id, event)
}

fn name(id: &EventTriggerType) -> &'static str {
    match id {
        EventTriggerType::PointerEnter => "OnPointerEnter",
        EventTriggerType::PointerExit => "OnPointerExit",
        EventTriggerType::PointerDown => "OnPointerDown",
        EventTriggerType::PointerUp => "OnPointerUp",
        EventTriggerType::PointerClick => "OnPointerClick",
        EventTriggerType::Drag => "OnDrag",
        EventTriggerType::Scroll => "OnScroll",
        _ => "other",
    }
}

// Way 2: hook the methods that call `Execute`.
macro_rules! methods {
    ($($hook:ident $method:literal)*) => {
        $(
            #[hook("UnityEngine.EventSystems", "EventTrigger", $method)]
            fn $hook(this: &mut EventTrigger, event: Gc<BaseEventData>) {
                if view::owns(this) {
                    guard("method", || log("method", $method, this, event))
                }
                $hook.original(this, event)
            }
        )*
        fn install_methods() {
            $(installed($method, $hook.install());)*
        }
    };
}
methods! {
    on_enter "OnPointerEnter"
    on_exit "OnPointerExit"
    on_down "OnPointerDown"
    on_up "OnPointerUp"
    on_click "OnPointerClick"
    on_drag "OnDrag"
    on_scroll "OnScroll"
}

// Way 3: replace the entries in the class's method table. No size limit, but it's ours to undo.
type Handler = unsafe extern "C-unwind" fn(*mut EventTrigger, Gc<BaseEventData>, *const c_void);
const METHODS: [&str; 7] = [
    "OnPointerEnter",
    "OnPointerExit",
    "OnPointerDown",
    "OnPointerUp",
    "OnPointerClick",
    "OnDrag",
    "OnScroll",
];
static OLD: [OnceLock<Handler>; 7] = [const { OnceLock::new() }; 7];

unsafe extern "C-unwind" fn from_table<const I: usize>(
    this: *mut EventTrigger,
    event: Gc<BaseEventData>,
    method: *const c_void,
) {
    let trigger = unsafe { &mut *this };
    if view::owns(trigger) {
        guard("table", || log("table", METHODS[I], trigger, event))
    }
    if let Some(old) = OLD[I].get() {
        unsafe { old(this, event, method) }
    }
}

/// Call after the first `EventTrigger` exists: the table is only filled in once the game uses the
/// class. Calling it again does nothing.
pub fn replace_table() {
    let new: [Handler; 7] = [
        from_table::<0>,
        from_table::<1>,
        from_table::<2>,
        from_table::<3>,
        from_table::<4>,
        from_table::<5>,
        from_table::<6>,
    ];
    let class = EventTrigger::class();
    let raw = ptr::from_ref(class.raw()).cast_mut();
    for (i, name) in METHODS.into_iter().enumerate() {
        if OLD[i].get().is_some() {
            continue;
        }
        // Looked up by name, because a wrong slot would crash the game.
        let method = class.methods().iter().find(|method| method.name() == name);
        let slot = method.map(|method| method.slot());
        let Some(slot) = slot.filter(|&slot| slot < class.raw().vtable_count) else {
            warn!("table: {name} has no slot");
            continue;
        };
        let entry =
            unsafe { &mut *(&raw mut (*raw).vtable).cast::<VirtualInvokeData>().add(slot.into()) };
        let Some(old) = entry.methodPtr else {
            warn!("table: slot {slot} for {name} is empty");
            continue;
        };
        let _ = OLD[i].set(unsafe { transmute::<unsafe extern "C" fn(), Handler>(old) });
        entry.methodPtr = Some(unsafe { transmute::<Handler, unsafe extern "C" fn()>(new[i]) });
        info!("table: replaced {name} in slot {slot}");
    }
}

fn log(way: &str, what: &str, this: &mut EventTrigger, event: Gc<BaseEventData>) -> Game {
    let Ok(mut event) = event.cast::<PointerEventData>() else { return Ok(()) };
    let hit = event.get_pointerCurrentRaycast()?;
    let (screen, world) = (hit.screenPosition, hit.worldPosition);
    let local = this.get_transform()?.InverseTransformPoint_Vector3_0(world.clone())?;
    let (pointer, scroll) = (event.get_pointerId()?, event.get_scrollDelta()?);
    info!(
        "{what} via {way}: pointer {pointer} local ({:.1}, {:.1}) screen ({:.1}, {:.1}) world \
         ({:.2}, {:.2}, {:.2}) scroll ({:.2}, {:.2})",
        local.x, local.y, screen.x, screen.y, world.x, world.y, world.z, scroll.x, scroll.y
    );
    Ok(())
}
