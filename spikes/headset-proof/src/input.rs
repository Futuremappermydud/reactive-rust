//! Pointer events, two ways at once. Each way logs them and still runs the original, so the ways
//! don't hide each other.
use crate::{Game, guard, installed, view};
use bs_cordl::UnityEngine::EventSystems::{
    BaseEventData, EventTrigger, EventTriggerType, PointerEventData,
};
use quest_hook::{
    hook,
    libil2cpp::{Gc, Type, WrapRaw, raw::VirtualInvokeData},
};
use std::{cell::Cell, ffi::c_void, mem::transmute, ptr, sync::OnceLock};
use tracing::{info, warn};

/// Log the first few `OnDrag` frames per way, then summarize the rest when drag ends.
const DRAG_LOG_LIMIT: u32 = 3;

thread_local! {
    static EXEC_DRAG: Cell<u32> = const { Cell::new(0) };
    static TABLE_DRAG: Cell<u32> = const { Cell::new(0) };
}

pub fn install() {
    installed("Execute", execute.install());
}

// Way 1: hook `Execute`, which every event goes through.
#[hook("UnityEngine.EventSystems", "EventTrigger", "Execute")]
fn execute(this: &mut EventTrigger, id: EventTriggerType, event: Gc<BaseEventData>) {
    if view::owns(this)
        && let Some(what) = name(&id)
    {
        guard("execute", || log("execute", &EXEC_DRAG, what, this, event))
    }
    execute.original(this, id, event)
}

fn name(id: &EventTriggerType) -> Option<&'static str> {
    Some(match id {
        EventTriggerType::PointerEnter => "OnPointerEnter",
        EventTriggerType::PointerExit => "OnPointerExit",
        EventTriggerType::PointerDown => "OnPointerDown",
        EventTriggerType::PointerUp => "OnPointerUp",
        EventTriggerType::PointerClick => "OnPointerClick",
        EventTriggerType::InitializePotentialDrag => "OnInitializePotentialDrag",
        EventTriggerType::BeginDrag => "OnBeginDrag",
        EventTriggerType::Drag => "OnDrag",
        EventTriggerType::EndDrag => "OnEndDrag",
        EventTriggerType::Drop => "OnDrop",
        EventTriggerType::Scroll => "OnScroll",
        _ => return None,
    })
}

// Way 2: replace the matching entries in the class's method table (both interface slots and the
// class's own slots). No size limit, unlike inline hooks on the 12-byte `On...` wrappers.
type Handler = unsafe extern "C-unwind" fn(*mut EventTrigger, Gc<BaseEventData>, *const c_void);
const METHODS: [&str; 11] = [
    "OnPointerEnter",
    "OnPointerExit",
    "OnPointerDown",
    "OnPointerUp",
    "OnPointerClick",
    "OnInitializePotentialDrag",
    "OnBeginDrag",
    "OnDrag",
    "OnEndDrag",
    "OnDrop",
    "OnScroll",
];
static OLD: [OnceLock<Handler>; 11] = [const { OnceLock::new() }; 11];

unsafe extern "C-unwind" fn from_table<const I: usize>(
    this: *mut EventTrigger,
    event: Gc<BaseEventData>,
    method: *const c_void,
) {
    let trigger = unsafe { &mut *this };
    if view::owns(trigger) {
        guard("table", || {
            log("table", &TABLE_DRAG, METHODS[I], trigger, event)
        })
    }
    if let Some(old) = OLD[I].get() {
        unsafe { old(this, event, method) }
    }
}

/// Call after the first `EventTrigger` exists: the table is only filled in once the game uses the
/// class. Calling it again does nothing.
pub fn replace_table() {
    let new: [Handler; 11] = [
        from_table::<0>,
        from_table::<1>,
        from_table::<2>,
        from_table::<3>,
        from_table::<4>,
        from_table::<5>,
        from_table::<6>,
        from_table::<7>,
        from_table::<8>,
        from_table::<9>,
        from_table::<10>,
    ];
    let class = EventTrigger::class();
    let raw = ptr::from_ref(class.raw()).cast_mut();
    let vtable_count = usize::from(class.raw().vtable_count);
    let vtable = unsafe { (&raw mut (*raw).vtable).cast::<VirtualInvokeData>() };
    for (i, name) in METHODS.into_iter().enumerate() {
        if OLD[i].get().is_some() {
            continue;
        }
        let Some(method) = class.methods().iter().find(|method| method.name() == name) else {
            warn!("table: {name} not found on EventTrigger");
            continue;
        };
        let target = ptr::from_ref(method.raw());
        let mut replaced = Vec::new();
        for slot in 0..vtable_count {
            let entry = unsafe { &mut *vtable.add(slot) };
            if !ptr::eq(entry.method, target) {
                continue;
            }
            let Some(old) = entry.methodPtr else {
                warn!("table: slot {slot} for {name} is empty");
                continue;
            };
            let _ = OLD[i].set(unsafe { transmute::<unsafe extern "C" fn(), Handler>(old) });
            entry.methodPtr = Some(unsafe { transmute::<Handler, unsafe extern "C" fn()>(new[i]) });
            replaced.push(slot);
        }
        if replaced.is_empty() {
            warn!("table: {name} had no matching vtable entries");
        } else {
            info!("table: replaced {name} in slots {replaced:?}");
        }
    }
}

fn log(
    way: &str,
    drag_count: &'static std::thread::LocalKey<Cell<u32>>,
    what: &str,
    this: &mut EventTrigger,
    event: Gc<BaseEventData>,
) -> Game {
    if what == "OnDrag" {
        let count = drag_count.get() + 1;
        drag_count.set(count);
        if count > DRAG_LOG_LIMIT {
            return Ok(());
        }
    } else {
        let count = drag_count.replace(0);
        if count > DRAG_LOG_LIMIT {
            info!(
                "OnDrag via {way}: {} more frames omitted",
                count - DRAG_LOG_LIMIT
            );
        }
    }
    if event.is_null() {
        return Ok(());
    }
    let Ok(mut event) = event.cast::<PointerEventData>() else {
        return Ok(());
    };
    if event.is_null() {
        return Ok(());
    }
    let hit = event.get_pointerCurrentRaycast()?;
    let (screen, world) = (hit.screenPosition, hit.worldPosition);
    let local = this
        .get_transform()?
        .InverseTransformPoint_Vector3_0(world.clone())?;
    let (pointer, scroll) = (event.get_pointerId()?, event.get_scrollDelta()?);
    info!(
        "{what} via {way}: pointer {pointer} local ({:.1}, {:.1}) screen ({:.1}, {:.1}) world \
         ({:.2}, {:.2}, {:.2}) scroll ({:.2}, {:.2})",
        local.x, local.y, screen.x, screen.y, world.x, world.y, world.z, scroll.x, scroll.y
    );
    Ok(())
}
