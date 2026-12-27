use crate::{Game, bsml, guard, input, installed};
use bs_cordl::{
    GlobalNamespace::MainFlowCoordinator,
    HMUI::{
        CurvedTextMeshPro, FlowCoordinator, ImageView, ViewController,
        ViewController_AnimationDirection as Direction, ViewController_AnimationType as Animation,
    },
    System,
    UnityEngine::{Color, EventSystems::EventTrigger, GameObject, Transform, Vector2},
};
use quest_hook::{
    hook,
    libil2cpp::{Gc, GcTracked, Il2CppString, RefType, SafePtr, Type},
};
use std::{
    cell::{Cell, RefCell},
    ptr,
};
use tracing::{info, warn};

#[derive(Clone)]
pub struct View {
    pub screen: SafePtr<ViewController>,
    /// On the box. Pointer events arrive here.
    pub target: SafePtr<EventTrigger>,
    pub image: SafePtr<ImageView>,
    pub label: SafePtr<CurvedTextMeshPro>,
    /// The coordinator it's open on.
    shown_by: Option<SafePtr<FlowCoordinator>>,
}
thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    /// How many changes are left, and when the next one is due.
    static ROUNDS: Cell<(u32, f32)> = const { Cell::new((0, 0.0)) };
}

pub fn install() {
    installed(
        "HandleScreenSystemBackButtonWasPressed",
        back_button.install(),
    );
}

/// The view, unless it was never built or the game destroyed it.
pub fn current() -> Option<View> {
    VIEW.with_borrow(|view| view.clone())
        .filter(|view| view.screen.is_awake())
}

/// Whether it's the one on our box.
pub fn owns(trigger: &EventTrigger) -> bool {
    VIEW.with_borrow(|view| {
        view.as_ref()
            .is_some_and(|view| ptr::eq(view.target.as_gc().get_pointer(), trigger))
    })
}

pub fn cs_type<T: Type>() -> Gc<System::Type> {
    Gc::from(
        ptr::from_ref(T::class().ty().reflection_object())
            .cast_mut()
            .cast::<System::Type>(),
    )
}

pub fn add<T: RefType>(mut object: Gc<GameObject>) -> Game<Gc<T>> {
    Ok(object.AddComponent_Type0(cs_type::<T>())?.cast().unwrap())
}

pub fn label(parent: Gc<Transform>, text: &str) -> Game<Gc<CurvedTextMeshPro>> {
    let mut object = GameObject::New_Il2CppString0(Il2CppString::new("ProofLabel"))?;
    // Inactive until it has a font, because a label without one logs warnings.
    object.SetActive(false)?;
    let mut label = add::<CurvedTextMeshPro>(object)?;
    label.set_font(bsml::font())?;
    label.set_fontSharedMaterial(bsml::font_material())?;
    label
        .get_rectTransform()?
        .SetParent__cordl_bool1(parent, false)?;
    label.set_text(Il2CppString::new(text))?;
    label.set_fontSize(4.0)?;
    label
        .get_rectTransform()?
        .set_sizeDelta(Vector2 { x: 60.0, y: 8.0 })?;
    object.SetActive(true)?;
    Ok(label)
}

fn build() -> Game<View> {
    let mut screen = bsml::view_controller();
    let parent = screen.get_transform()?;
    let mut label = label(parent, "Reactive proof")?;
    label
        .get_rectTransform()?
        .set_anchoredPosition(Vector2 { x: 0.0, y: 25.0 })?;
    let object = GameObject::New_Il2CppString0(Il2CppString::new("ProofBox"))?;
    let mut image = add::<ImageView>(object)?;
    image
        .get_rectTransform()?
        .SetParent__cordl_bool1(parent, false)?;
    image
        .get_rectTransform()?
        .set_sizeDelta(Vector2 { x: 40.0, y: 20.0 })?;
    image.set_material(bsml::no_glow_material())?;
    image.set_color(Color {
        r: 0.2,
        g: 0.5,
        b: 1.0,
        a: 1.0,
    })?;
    let target = add::<EventTrigger>(object)?;
    input::replace_table();
    info!("view built");
    Ok(View {
        screen: screen.into_safe_ptr(),
        target: target.into_safe_ptr(),
        image: image.into_safe_ptr(),
        label: label.into_safe_ptr(),
        shown_by: None,
    })
}

/// Does nothing if it's already open or a transition is under way.
pub fn open() -> Game {
    let main = bsml::main_flow_coordinator();
    if main.is_null() {
        warn!("open: main flow coordinator is not available yet");
        return Ok(());
    }
    let main = main.into_safe_ptr();
    if !main.is_awake() {
        warn!("open: main flow coordinator is not awake");
        return Ok(());
    }
    let view = match current() {
        Some(view) => view,
        None => build()?,
    };
    let mut screen = view.screen.as_gc();
    let shown = view.shown_by.as_ref().is_some_and(|flow| flow.is_awake());
    VIEW.set(Some(view));
    if shown {
        return Ok(());
    }
    let mut flow = main.as_gc().YoungestChildFlowCoordinatorOrSelf()?;
    if flow.get_isInTransition()? || screen.get_isInTransition()? {
        return Ok(());
    }
    flow.PresentViewController(screen, Gc::null(), Direction::Horizontal, false)?;
    // Only now, so that a failed attempt can be repeated.
    let shown_by = Some(flow.into_safe_ptr());
    VIEW.with_borrow_mut(|view| view.as_mut().expect("just set").shown_by = shown_by);
    // BSML's hook clears the title and hides the back button while presenting, so these come after.
    // `set_showBackButton` only sets the backing field; `_screenSystem.SetBackButton` shows the
    // button immediately.
    flow.SetTitle(Il2CppString::new("Reactive proof"), Animation::In)?;
    flow.set_showBackButton(true)?;
    if !flow._screenSystem.is_null() {
        flow._screenSystem.SetBackButton(true, true)?;
    }
    Ok(())
}

/// Does nothing if it isn't open or a transition is under way.
pub fn close() -> Game {
    let Some(view) = current() else { return Ok(()) };
    let Some(flow) = view.shown_by.filter(|flow| flow.is_awake()) else {
        return Ok(());
    };
    let mut screen = view.screen.as_gc();
    let mut flow = flow.as_gc();
    if flow.get_isInTransition()? || screen.get_isInTransition()? {
        return Ok(());
    }
    flow.set_showBackButton(false)?;
    flow.DismissViewController(screen, Direction::Horizontal, Gc::null(), false)?;
    VIEW.with_borrow_mut(|view| view.as_mut().expect("still there").shown_by = None);
    Ok(())
}

#[hook("HMUI", "FlowCoordinator", "HandleScreenSystemBackButtonWasPressed")]
fn back_button(this: &mut FlowCoordinator) {
    let shown_by = current().and_then(|view| view.shown_by);
    if shown_by.is_some_and(|flow| ptr::eq(flow.as_gc().get_pointer(), this)) {
        guard("back button", close)
    } else {
        back_button.original(this)
    }
}

/// Opens and closes the view 20 times, one change per second.
pub fn start_rounds() -> Game {
    ROUNDS.set((40, 0.0));
    Ok(())
}

pub fn tick(now: f32) -> Game {
    let (left, next) = ROUNDS.get();
    if left == 0 || now < next {
        return Ok(());
    }
    ROUNDS.set((left - 1, now + 1.0));
    if left % 2 == 0 {
        return open();
    }
    close()?;
    info!("round {} of 20: opened and closed", 20 - left / 2);
    Ok(())
}

pub fn restart_game() -> Game {
    let main = bsml::main_flow_coordinator();
    if main.is_null() {
        warn!("restart_game: main flow coordinator is not available");
        return Ok(());
    }
    let Ok(main) = main.cast::<MainFlowCoordinator>() else {
        warn!("restart_game: failed to cast to MainFlowCoordinator");
        return Ok(());
    };
    let mut helper = main._menuTransitionsHelper;
    if helper.is_null() {
        warn!("restart_game: _menuTransitionsHelper is null");
        return Ok(());
    }
    helper.RestartGame(Gc::null())?;
    Ok(())
}
