# Headset Proof Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Find out on a real headset whether a mod written only in Rust can get frame events, pointer events and a button in BSML's menu, and what calls into the game cost.

**Architecture:** One throwaway mod in `spikes/headset-proof` that shares nothing with the library. It hooks the game through Flamingo and calls BSML's exported C++ functions directly. It tries all three ways of getting pointer events at once, so one session with the headset settles which one we use.

**Tech Stack:** Rust `nightly-2026-08-13`, `quest_hook`, `bs_cordl` v4700.3.0, `scotland2_rs` v0.2.7, BSML 0.7.1, `cargo-ndk`, `qpm2`, Android NDK 27.3.

**Spec:** [2026-12-27-reactive-quest-design.md](../specs/2026-12-27-reactive-quest-design.md), milestone 1, with sections 5.2, 5.7, 5.8, 5.9 and 5.12.

I already built this mod in a scratch folder with these exact versions. It compiles, links, and every BSML function it calls is in the released BSML 0.7.1. It has never run in the game, and that's what this plan is for.

## Global Constraints

- Pure Rust: no C++ and no shell scripts. If all three input ways fail, stop and ask. Don't add C++.
- Beat Saber 1.47.0 (`1.47.0_38915`) with its core mods, on a headset with developer mode on.
- Exact commits, pinned in `Cargo.lock`: `quest_hook` at `bddef077db9a9ecadd61427b005e92ca72ca2c0f` and `flamingo_rs` at `6692544667a701fb3b6b8ff20754c24525592a84`.
- It's throwaway. The library never depends on it, and it gets no tests and no `.qmod`.
- Our code in a hook or callback runs inside `guard`. The game's original function runs outside it, because a C# exception that meets a Rust `catch_unwind` ends the game.
- Unity objects we keep are held in a `SafePtr`, and `is_awake()` is checked before each use. Touching a destroyed one inside `guard` ends the game.
- Commit messages end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

Steps marked **[headset]** need the game running, and most need someone wearing the headset. Do every other step of Tasks 1 to 4 first. Then the headset steps fit in one session.

## Learned while building it

- The bindings return `Result`, so the hook macro's short form, `#[hook(Canvas::SendPreWillRenderCanvases)]`, doesn't compile. Use the form with three names.
- `#[hook]` makes a `static` with the function's name. A local variable with that name won't compile.
- `Gc::cast::<T>()` goes down to a subclass and is checked. `type_cast` only goes up.
- Structs like `Vector3` are `Clone` only with the bindings' `derive_Clone` feature, and never `Copy`.
- BSML's helper functions need the main menu to exist. Call them from a button's callback or later, not from `late_load`.
- BSML hooks the main menu so that a screen it doesn't know gets no title and no back button. Set both after presenting.

## Review Focus

1. The view is opened while it's already open. Nothing should happen (Task 2).
2. The back button is pressed twice, quickly. The view should close once, and the menu should still work (Task 2).
3. The game rebuilds its menus while we still hold the old view. It should be built again, and the old one never touched (Task 2).
4. Our code panics inside a callback that C++ called. It should be logged, and the game should go on (Task 2).
5. The trigger is pressed on the box and released somewhere else. We need to know which events arrive, so the library can send the missing ones (Task 3).

## Files

Paths in the tasks are relative to `spikes/headset-proof/`, unless they start with `docs/`.

| File in `spikes/headset-proof/` | What's in it |
|---|---|
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.gitignore` | Versions, and the game types we use |
| `README.md` | The build, install and log commands |
| `src/lib.rs` | Entry points, the menu buttons, and `guard` |
| `src/frames.rs` | The frame hook and its counters |
| `src/bsml.rs` | BSML's C++ functions, called from Rust |
| `src/view.rs` | Building, opening and closing the view |
| `src/input.rs` | Pointer events, three ways |
| `src/measure.rs` | Timings |

What we find goes into `docs/headset-proof.md`.

---

### Task 1: A mod that loads and counts frames

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `.gitignore`, `README.md`, `src/lib.rs`, `src/frames.rs`

**Interfaces:**
- Produces:

```rust
// lib.rs
pub type Game<T = ()> = quest_hook::libil2cpp::Result<T>;  // a C# exception comes back as `Err`
pub fn guard(what: &str, f: impl FnOnce() -> Game);
// frames.rs
pub fn install();
```

- [ ] **Step 1: Create the crate**

`git switch -c headset-proof`. If the design and the plans aren't committed yet, they go in first:

```bash
git add docs/superpowers/specs docs/superpowers/plans
git commit -m "Add the design and the first two plans"
```

Then in `spikes/headset-proof/`:

```toml
# Cargo.toml
[package]
name = "reactive_proof"
version = "0.0.1"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
quest_hook = { git = "https://github.com/QuestPackageManager/quest-hook-rs.git", default-features = false, features = ["il2cpp_v39", "flamingo", "util", "cache"] }
scotland2_rs = { git = "https://github.com/QuestPackageManager/scotland2_rs.git", tag = "v0.2.7" }
tracing = "0.1"

[dependencies.bs_cordl]
git = "https://github.com/QuestPackageManager/bs-cordl-rust.git"
tag = "v4700.3.0"
features = [
    "derive_Clone",
    "HMUI+CurvedTextMeshPro", "HMUI+FlowCoordinator", "HMUI+ImageView", "HMUI+ViewController",
    "MenuTransitionsHelper", "TMPro+TMP_FontAsset", "TMPro+TMP_Text",
    "UnityEngine+Canvas", "UnityEngine+Color", "UnityEngine+Component", "UnityEngine+GameObject", "UnityEngine+Material",
    "UnityEngine+Object", "UnityEngine+RectTransform", "UnityEngine+Resources", "UnityEngine+Time", "UnityEngine+Transform",
    "UnityEngine+Vector2", "UnityEngine+Vector3", "UnityEngine+UI+Graphic",
    "UnityEngine+EventSystems+BaseEventData", "UnityEngine+EventSystems+EventTrigger", "UnityEngine+EventSystems+EventTriggerType",
    "UnityEngine+EventSystems+PointerEventData", "UnityEngine+EventSystems+RaycastResult",
    "UnityEngine+SceneManagement+Scene", "UnityEngine+SceneManagement+SceneManager",
]

[profile.release]
panic = "unwind"

# Keeps it out of the library's workspace
[workspace]
```

```toml
# rust-toolchain.toml
[toolchain]
channel = "nightly-2026-08-13"
targets = ["aarch64-linux-android"]
```

`.gitignore` holds `/target`. Then pin the two crates that have no version tag. Everything from the same repository moves together:

```bash
cargo update -p quest_hook --precise bddef077db9a9ecadd61427b005e92ca72ca2c0f
cargo update -p flamingo_rs --precise 6692544667a701fb3b6b8ff20754c24525592a84
```

- [ ] **Step 2: Write `src/lib.rs`**

```rust
mod frames;

use std::panic::{AssertUnwindSafe, catch_unwind};
use tracing::{error, info};

/// What calls into the game return: C# exceptions come back as `Err`.
pub type Game<T = ()> = quest_hook::libil2cpp::Result<T>;

#[unsafe(no_mangle)]
extern "C" fn setup(info: &mut scotland2_rs::scotland2_raw::CModInfo) {
    *info = scotland2_rs::ModInfo {
        id: "reactive_proof".into(),
        version: "0.0.1".into(),
        version_long: 1,
    }
    .into();
    quest_hook::setup_log("reactive_proof");
}

#[unsafe(no_mangle)]
extern "C" fn late_load() {
    guard("late_load", || {
        frames::install();
        info!("loaded");
        Ok(())
    });
}

/// Runs our own code inside a hook or callback. Logs panics and game errors instead of letting them out.
pub fn guard(what: &str, f: impl FnOnce() -> Game) {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => error!("{what}: game error: {e:?}"),
        Err(_) => error!("{what}: panicked"),
    }
}
```

- [ ] **Step 3: Write `src/frames.rs`**

```rust
#[hook("UnityEngine", "Canvas", "SendPreWillRenderCanvases")]
fn canvas_frame() {
    guard("frame", step);
    canvas_frame.original()
}
```

`step() -> Game` compares `Time::get_frameCount()?` with the previous call's. A jump of more than one counts as skipped, and the same number again counts as repeated. Every 5 seconds it logs one line and starts counting again:

`frames scene=MainMenu calls=360 skipped=0 repeated=0 us=3.1`

The scene is `SceneManager::GetActiveScene()?.get_name()?`, and `us` is our own time per call on average.

- [ ] **Step 4: Write `README.md`**

````markdown
Throwaway mod for milestone 1. Plan: `docs/superpowers/plans/2026-12-27-headset-proof.md`

```sh
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.3.13750724"
cargo ndk -t arm64-v8a -p 29 build --release
adb push target/aarch64-linux-android/release/libreactive_proof.so /sdcard/ModData/com.beatgames.beatsaber/Modloader/mods/
adb shell am force-stop com.beatgames.beatsaber && adb logcat -c
adb shell am start com.beatgames.beatsaber/com.unity3d.player.UnityPlayerGameActivity
adb logcat -s reactive_proof
```

Keep the headset awake while it's on a desk, and undo that afterwards:

```sh
adb shell am broadcast -a com.oculus.vrpowermanager.prox_close
adb shell am broadcast -a com.oculus.vrpowermanager.automation_disable
```

After a crash:

```sh
adb logcat -b crash -d | $ANDROID_NDK_HOME/ndk-stack -sym target/aarch64-linux-android/release
```
````

Those broadcasts are from [Meta's docs](https://developers.meta.com/horizon/documentation/unity/meta-xr-operator/quest/).

- [ ] **Step 5: Build it and look inside**

Run the first two README commands. The first time, that downloads the toolchain's Android part and the bindings, which take about 750 MB in `~/.cargo`. Then:

```bash
$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin/llvm-readelf -d --dyn-syms target/aarch64-linux-android/release/libreactive_proof.so | grep -E "NEEDED|setup|late_load"
```

Expected: no warnings, `libflamingo.so` is needed, and both `setup` and `late_load` are listed.

- [ ] **Step 6: Commit**

```bash
git add spikes/headset-proof
git commit -m "Add a throwaway mod that counts frames"
```

- [ ] **Step 7: [headset] Start it**

Install and start it with the README commands. The headset can lie on a desk.
Expected in the log: `loaded`, then a `frames` line every 5 seconds with `skipped=0`.

- [ ] **Step 8: [headset] Play a song**

Play for 30 seconds, pause for 10, go on, and leave the song.
Expected: `skipped=0` in the song and on the pause screen. A line that spans a loading screen may differ. `repeated` can be above 0, because the game sometimes asks Unity for an extra canvas update. Note how often, and note `us` during the song.

---

### Task 2: A view opened from BSML's mod menu

**Files:**
- Create: `src/bsml.rs`, `src/view.rs`
- Modify: `src/lib.rs`, `src/frames.rs`

**Interfaces:**
- Consumes: `Game` and `guard` from Task 1.
- Produces:

```rust
// bsml.rs
pub fn menu_button(text: &'static str, hint: &str, on_click: fn() -> Game);
pub fn view_controller() -> Gc<ViewController>;
pub fn main_flow_coordinator() -> Gc<FlowCoordinator>;
pub fn font() -> Gc<TMP_FontAsset>;
pub fn font_material() -> Gc<Material>;
pub fn no_glow_material() -> Gc<Material>;
// view.rs
pub struct View {
    pub screen: SafePtr<ViewController>,
    shown_by: Option<SafePtr<FlowCoordinator>>,  // the coordinator it's open on
}
pub fn install();
pub fn current() -> Option<View>;               // `None` if it was never built or the game destroyed it
pub fn label(parent: Gc<Transform>, text: &str) -> Game<Gc<CurvedTextMeshPro>>;
pub fn open() -> Game;
pub fn close() -> Game;
pub fn start_rounds() -> Game;
pub fn tick(now: f32) -> Game;                  // `frames::step` calls it with `Time::get_unscaledTime()?`
pub fn restart_game() -> Game;
```

- [ ] **Step 1: Write `src/bsml.rs`**

`lib.rs` needs `#![feature(raw_dylib_elf)]` and `#![allow(incomplete_features)]` for it.

This is the one place where the bytes have to be exactly right, so here it is in full. I ran the callback part against real C++ on a Mac (with the Mac's layout): copied, moved, called and destroyed, with nothing leaked.

```rust
//! BSML's C++ functions, called from Rust. Section 5.8 of the design explains the layouts.
use crate::{Game, guard};
use bs_cordl::{
    HMUI::{FlowCoordinator, ViewController},
    System,
    TMPro::TMP_FontAsset,
    UnityEngine::Material,
};
use quest_hook::libil2cpp::Gc;
use std::{
    ffi::c_void,
    mem::{ManuallyDrop, offset_of},
    ptr,
    rc::Rc,
};

/// `std::string_view`
#[repr(C)]
struct Str {
    ptr: *const u8,
    len: usize,
}
impl Str {
    fn new(s: &str) -> Self {
        Str { ptr: s.as_ptr(), len: s.len() }
    }
}

/// What libc++ keeps behind a `std::function<void()>`. The order of `Methods` is fixed by libc++.
#[repr(C)]
struct Object {
    methods: &'static Methods,
    callback: ManuallyDrop<Rc<dyn Fn()>>,
}
#[repr(C)]
struct Table {
    offset_to_top: isize,
    type_info: *const c_void,
    methods: Methods,
}
#[repr(C)]
struct Methods {
    drop: unsafe extern "C" fn(*mut Object),
    drop_and_free: unsafe extern "C" fn(*mut Object),
    copy: unsafe extern "C" fn(*const Object) -> *mut Object,
    copy_to: unsafe extern "C" fn(*const Object, *mut Object),
    destroy: unsafe extern "C" fn(*mut Object),
    destroy_and_free: unsafe extern "C" fn(*mut Object),
    call: unsafe extern "C" fn(*mut Object),
    target: unsafe extern "C" fn(*const Object, *const c_void) -> *const c_void,
    target_type: unsafe extern "C" fn(*const Object) -> *const c_void,
}
unsafe impl Sync for Table {}
static TABLE: Table = Table {
    offset_to_top: 0,
    type_info: ptr::null(),
    methods: Methods {
        drop: end,
        drop_and_free: end_and_free,
        copy,
        copy_to,
        destroy: end,
        destroy_and_free: end_and_free,
        call,
        target,
        target_type,
    },
};

unsafe extern "C" fn end(o: *mut Object) {
    unsafe { ManuallyDrop::drop(&mut (*o).callback) }
}
unsafe extern "C" fn end_and_free(o: *mut Object) {
    unsafe {
        end(o);
        drop(Box::from_raw(o))
    }
}
unsafe extern "C" fn copy(o: *const Object) -> *mut Object {
    unsafe { Object::boxed((*(*o).callback).clone()) }
}
unsafe extern "C" fn copy_to(o: *const Object, to: *mut Object) {
    unsafe { to.write(Object { methods: (*o).methods, callback: (*o).callback.clone() }) }
}
unsafe extern "C" fn call(o: *mut Object) {
    unsafe { ((*o).callback)() }
}
unsafe extern "C" fn target(_: *const Object, _: *const c_void) -> *const c_void {
    ptr::null()
}
unsafe extern "C" fn target_type(_: *const Object) -> *const c_void {
    ptr::null()
}
impl Object {
    fn boxed(f: Rc<dyn Fn()>) -> *mut Object {
        Box::into_raw(Box::new(Object { methods: &TABLE.methods, callback: ManuallyDrop::new(f) }))
    }
}

/// `std::function<void()>` as the Android NDK lays it out.
#[repr(C, align(16))]
struct Function {
    inline: [usize; 4],
    object: *mut Object,
}
const _: () = assert!(size_of::<Function>() == 48 && offset_of!(Function, object) == 32);
impl Function {
    fn new(f: Rc<dyn Fn()>) -> Self {
        Function { inline: [0; 4], object: Object::boxed(f) }
    }
}
impl Drop for Function {
    /// In C++ the caller destroys its arguments, whatever the function left in them.
    fn drop(&mut self) {
        let Some(object) = ptr::NonNull::new(self.object) else { return };
        let inside = ptr::eq(self.object.cast(), &self.inline);
        unsafe {
            let m = *object.cast::<&Methods>().as_ptr();
            if inside { (m.destroy)(self.object) } else { (m.destroy_and_free)(self.object) }
        }
    }
}

#[link(name = "libbsml.so", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "C-unwind" {
    #[link_name = "_ZN4BSML8Register18RegisterMenuButtonENSt6__ndk117basic_string_viewIcNS1_11char_traitsIcEEEES5_NS1_8functionIFvvEEE"]
    fn register_menu_button(text: Str, hint: Str, on_click: *mut c_void) -> *mut c_void;
    #[link_name = "_ZN4BSML7Helpers20CreateViewControllerEPN6System4TypeE"]
    fn create_view_controller(ty: Gc<System::Type>) -> Gc<ViewController>;
    #[link_name = "_ZN4BSML7Helpers22GetMainFlowCoordinatorEv"]
    fn get_main_flow_coordinator() -> Gc<FlowCoordinator>;
    #[link_name = "_ZN4BSML7Helpers15GetMainTextFontEv"]
    fn get_main_text_font() -> Gc<TMP_FontAsset>;
    #[link_name = "_ZN4BSML7Helpers21GetMainUIFontMaterialEv"]
    fn get_main_ui_font_material() -> Gc<Material>;
    #[link_name = "_ZN4BSML7Helpers14GetUINoGlowMatEv"]
    fn get_ui_no_glow_mat() -> Gc<Material>;
}

/// Adds a button to BSML's mod menu.
pub fn menu_button(text: &'static str, hint: &str, on_click: fn() -> Game) {
    let mut callback = Function::new(Rc::new(move || guard(text, on_click)));
    unsafe { register_menu_button(Str::new(text), Str::new(hint), (&raw mut callback).cast()) };
}
// The rest only work once the main menu exists, for example in a button's callback.
pub fn view_controller() -> Gc<ViewController> {
    unsafe { create_view_controller(crate::view::cs_type::<ViewController>()) }
}
pub fn main_flow_coordinator() -> Gc<FlowCoordinator> {
    unsafe { get_main_flow_coordinator() }
}
pub fn font() -> Gc<TMP_FontAsset> {
    unsafe { get_main_text_font() }
}
pub fn font_material() -> Gc<Material> {
    unsafe { get_main_ui_font_material() }
}
pub fn no_glow_material() -> Gc<Material> {
    unsafe { get_ui_no_glow_mat() }
}
```

- [ ] **Step 2: Write `src/view.rs`**

Two helpers that aren't obvious:

```rust
pub fn cs_type<T: Type>() -> Gc<System::Type> {
    Gc::from(ptr::from_ref(T::class().ty().reflection_object()).cast_mut().cast::<System::Type>())
}
pub fn add<T: RefType>(mut object: Gc<GameObject>) -> Game<Gc<T>> {
    Ok(object.AddComponent_Type0(cs_type::<T>())?.cast().unwrap())
}
```

The view, built the first time it opens, with a `view built` line in the log:

| | Label | Box |
|---|---|---|
| Component | `CurvedTextMeshPro` | `ImageView` |
| Material | `bsml::font()`, `bsml::font_material()` | `bsml::no_glow_material()` |
| Size and place | 60 × 8, font size 4, at (0, 25) | 40 × 20, in the center |
| Looks | `Reactive proof` | red 0.2, green 0.5, blue 1.0 |

A label's object stays inactive until its font and text are set. Both use `SetParent__cordl_bool1(parent, false)`.

- `open` does nothing if the view is already shown. It presents on `main_flow_coordinator().YoungestChildFlowCoordinatorOrSelf()?` and remembers that coordinator. Then it calls `SetTitle` and `set_showBackButton(true)`, in that order and after presenting.
- `close` calls `DismissViewController` on the coordinator that showed it.
- The back button is a hook on `"HMUI", "FlowCoordinator", "HandleScreenSystemBackButtonWasPressed"`. If `this` is the coordinator showing our view, it closes the view. Otherwise the original runs.
- `start_rounds` makes `tick` open and close the view 20 times, one change per second, with a line for each round.
- `restart_game` takes the first of `Resources::FindObjectsOfTypeAll_Type0(cs_type::<MenuTransitionsHelper>())?` and calls `RestartGame(Gc::null())`.

- [ ] **Step 3: Add the menu buttons in `late_load`**

| Button | Calls |
|---|---|
| `Proof: open` | `view::open` |
| `Proof: 20 rounds` | `view::start_rounds` |
| `Proof: restart` | `view::restart_game` |
| `Proof: panic` | `panic!("on purpose")` |

- [ ] **Step 4: Build it**

Run the README's build command and the check from Task 1, step 5.
Expected: no warnings, and `libbsml.so` is needed too.

- [ ] **Step 5: Commit**

```bash
git add spikes/headset-proof
git commit -m "Open a view from BSML's mod menu"
```

- [ ] **Step 6: [headset] Go through this list**

| Do | Expect |
|---|---|
| Open BSML's mod menu | The `Proof` buttons |
| `Proof: open` | The label, the blue box, the title `Reactive proof` and a back button. The side panels are gone |
| Back | The main menu, with its side panels and without our title |
| Open it again, then press back twice, quickly | It closes once, and the menu still works |
| `Proof: 20 rounds` | 20 lines in the log, no second `view built`, no `game error` |
| `Proof: panic` | `on purpose` in the log, and the game goes on |
| `Proof: restart`, then `Proof: open` | The buttons are back, a second `view built`, and the view works |

---

### Task 3: Pointer events, three ways at once

**Files:**
- Create: `src/input.rs`
- Modify: `src/lib.rs`, `src/view.rs`

**Interfaces:**
- Consumes: `View`, `add` and `guard`.
- Produces: `input::install()`, called in `late_load`, and `input::replace_table()`.
- Adds to `view.rs`: the field `pub target: SafePtr<EventTrigger>` in `View`, and `pub fn owns(trigger: &EventTrigger) -> bool`, which compares it with ours. `build` adds the `EventTrigger` to the box and then calls `input::replace_table()`.

- [ ] **Step 1: Write `src/input.rs`**

Each way logs events from our box, and always runs the original too, so the ways don't hide each other.

1. **`execute`:** a hook on `"UnityEngine.EventSystems", "EventTrigger", "Execute"` with `(this: &mut EventTrigger, id: EventTriggerType, event: Gc<BaseEventData>)`.
2. **`method`:** hooks on `OnPointerEnter`, `OnPointerExit`, `OnPointerDown`, `OnPointerUp`, `OnPointerClick`, `OnDrag` and `OnScroll`, each with `(this: &mut EventTrigger, event: Gc<BaseEventData>)`.
3. **`table`:** our own functions in the class's method table:

```rust
// Way 3: replace the entries in the class's method table. No size limit, but it's ours to undo.
type Handler = unsafe extern "C-unwind" fn(*mut EventTrigger, Gc<BaseEventData>, *const c_void);
const SLOTS: [(usize, &str); 7] = [
    (21, "OnPointerEnter"),
    (22, "OnPointerExit"),
    (25, "OnPointerDown"),
    (26, "OnPointerUp"),
    (27, "OnPointerClick"),
    (23, "OnDrag"),
    (30, "OnScroll"),
];
static OLD: [OnceLock<Handler>; 7] = [const { OnceLock::new() }; 7];
unsafe extern "C-unwind" fn from_table<const I: usize>(
    this: *mut EventTrigger,
    event: Gc<BaseEventData>,
    method: *const c_void,
) {
    let trigger = unsafe { &mut *this };
    if view::owns(trigger) {
        guard("table", || log("table", SLOTS[I].1, trigger, event))
    }
    if let Some(old) = OLD[I].get() {
        unsafe { old(this, event, method) }
    }
}
/// Call after the first `EventTrigger` exists: the table is only filled in once the game uses the class.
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
    let class = ptr::from_ref(EventTrigger::class().raw()).cast_mut();
    for (i, (slot, name)) in SLOTS.iter().enumerate() {
        if OLD[i].get().is_some() {
            continue;
        }
        let entry = unsafe {
            &mut *(&raw mut (*class).vtable)
                .cast::<quest_hook::libil2cpp::raw::VirtualInvokeData>()
                .add(*slot)
        };
        let Some(old) = entry.methodPtr else {
            warn!("table: no {name} in slot {slot}");
            continue;
        };
        let _ = OLD[i].set(unsafe { transmute::<unsafe extern "C" fn(), Handler>(old) });
        entry.methodPtr = Some(unsafe { transmute::<Handler, unsafe extern "C" fn()>(new[i]) });
    }
    info!("table: replaced");
}
```

`install` logs `hook <name>: installed`, or the error. A failed hook is a result here, not a reason to stop. Flamingo refuses functions with fewer than five instructions, and that shows up as `error installing hook`.

One line per event, for example:

`OnPointerDown via execute: pointer -1 local (12.4, -3.0) screen (81.2, 40.6) world (0.31, 1.42, 2.60) scroll (0.00, 0.00)`

`screen` and `world` come from `get_pointerCurrentRaycast()?`, and `local` is `this.get_transform()?.InverseTransformPoint_Vector3_0(world)?`.

- [ ] **Step 2: Build it**

Run the README's build command. Expected: no warnings.

- [ ] **Step 3: Commit**

```bash
git add spikes/headset-proof
git commit -m "Log pointer events in three ways"
```

- [ ] **Step 4: [headset] Go through this list with the right hand, then with the left**

Pull the trigger once to make a hand the active one.

| Do | Expect |
|---|---|
| Point at the box, then away | `OnPointerEnter`, `OnPointerExit` |
| Press and let go | `OnPointerDown`, `OnPointerUp`, `OnPointerClick` |
| Press, move, let go | `OnDrag` lines in between |
| Push the thumbstick up and down over the box | `OnScroll`, with `scroll` changing sign |
| Press near each corner | `local` near (±20, ±10) |
| Press on the box, let go beside it | Write down exactly which lines come, and in what order |

- [ ] **Step 5: Decide**

- Use the first of the three ways, in the order of step 1, that logged every event with both hands.
- If `local` is wrong near the corners, compare `screen` with the box's corners instead. Beat Saber's screens are curved, so one of the two may be off.
- If no way logged every event, stop and ask before doing anything else.

---

### Task 4: Timings

**Files:**
- Create: `src/measure.rs`
- Modify: `src/lib.rs`, `src/view.rs`

**Interfaces:**
- Consumes: `view::open`, `view::current`, `view::label`.
- Produces: `measure::run() -> Game`, behind a `Proof: measure` button.
- Adds to `View`: `pub image: SafePtr<ImageView>` and `pub label: SafePtr<CurvedTextMeshPro>`.

- [ ] **Step 1: Write `src/measure.rs`**

It opens the view if needed and times each of these six times with `Instant`:

| Name | What it calls |
|---|---|
| `1,000 position writes` | `RectTransform::set_anchoredPosition` on the box, with changing values |
| `1,000 color writes` | `ImageView::set_color` on the box, with changing values |
| `1,000 text measurements` | `GetPreferredValues_Il2CppString_f32_f32_3(text, 60.0, 0.0)` on the label, with a new string each time |
| `100 new labels` | `view::label`, then `Object::Destroy_Object1` on its game object |

The first run includes looking the methods up, so it's logged by itself: `measure: 1,000 color writes: first 2.100 ms, median 1.400 ms`

- [ ] **Step 2: Build it and commit**

Run the README's build command. Expected: no warnings.

```bash
git add spikes/headset-proof
git commit -m "Time calls into the game"
```

- [ ] **Step 3: [headset] Press `Proof: measure` three times**

Expected: 12 lines and no `game error`. Use the third set, once everything has warmed up.

---

### Task 5: Write down what we found

**Files:**
- Create: `docs/headset-proof.md`
- Modify: `docs/superpowers/specs/2026-12-27-reactive-quest-design.md`

- [ ] **Step 1: Write `docs/headset-proof.md`**

- The headset (`adb shell getprop ro.product.model`), the game and BSML versions, and the date.
- A row for each "Done when" line of milestone 1: passed or not, with the log lines that show it.
- The timings, `us` in the menu and in a song, and how often frames repeated.
- Which way input works, which coordinates are right, and what happens when the trigger is released beside the box.
- Anything that surprised us.

- [ ] **Step 2: Update the design**

- Section 1: the rows marked **Not tested** and **Not measured**.
- Section 5.7: the way we use, and the ones we don't need.
- Section 5.12: keep or change the three targets. The one for 50 animated properties is 1 ms, which leaves about 15 µs per write. So `1,000 position writes` should take less than 15 ms.
- Section 7: the risks about hooks not working and about older headsets being too slow.

- [ ] **Step 3: Clean up the headset**

```bash
adb shell rm /sdcard/ModData/com.beatgames.beatsaber/Modloader/mods/libreactive_proof.so
adb shell am broadcast -a com.oculus.vrpowermanager.automation_disable
```

- [ ] **Step 4: Commit and report**

```bash
git add docs/headset-proof.md docs/superpowers/specs spikes/headset-proof
git commit -m "Write down what the headset test found"
```

Report every check that didn't pass before anyone starts milestone 5. The mod itself is deleted once milestone 5 works.
