# Reactive Quest

Build reactive Beat Saber mod menus in Rust and test them on a desktop. The same components mount into Unity on Android and an in-memory backend in tests.

**0.1.0-alpha.1** is a source preview. The Android bindings target Beat Saber `1.47.0_38915`. Earlier [headset checks](docs/headset-proof.md) used Scotland2 0.2.0, BSML 0.7.1 and Flamingo. The new settings controls still need device testing.

## Try it

Install Rust through rustup, then run these commands in the checkout. Cargo uses the nightly pinned in `rust-toolchain.toml` for callable signals. The initial dependency fetch needs Git and network access.

```sh
cargo test --locked -p counter
cargo doc --locked -p reactive_quest --no-deps --open
```

The [example mod](examples/counter/src/lib.rs) registers **Counter** and **Example settings**. Its settings are local to the screen. Changing them does not change the game's audio or language.

For another crate, add this dependency with the path adjusted to your checkout. Use the same nightly and set `panic = "unwind"` under `[profile.release]` at your workspace root so component and callback panics can be caught.

```toml
[dependencies]
reactive_quest = { path = "../reactive-rust/crates/reactive_quest" }
```

```rust
use reactive_quest::prelude::*;

#[component]
fn Settings() -> impl View {
    let sound = signal(true);
    let volume = signal(70.0);
    let language = signal("English");

    ui! {
        Column(width: 78, gap: 2) {
            Setting("Sound") { Toggle(sound) }
            Setting("Volume") { Slider(volume, range: 0.0..=100.0, step: 5) }
            Setting("Language") { Dropdown(language, options: ["English", "French"]) }
            if sound() { Label("Volume is at {volume:.0}%") }
        }
    }
}

#[test]
fn changes_volume() {
    let ui = reactive_quest::testing::mount(|| ui! { Settings() });
    ui.find("+").click();
    assert!(ui.has_text("Volume is at 75%"));
}
```

A component runs once per mount. Read signals in live properties, interpolated strings, control flow or effects to follow updates. Use `peek()` for a snapshot. Passing the signal itself to a control binds it in both directions.

- `Toggle` takes a boolean signal. Customize its captions with `labels: ("No", "Yes")`.
- `Slider` takes a `Signal<f32>`. Use the buttons, scroll over the value, or drag horizontally. Steps start at the lower bound. The upper bound remains reachable when the step does not divide the range evenly.
- `Dropdown` expands inline. Supply an array, slice or vector of choices with `Clone + PartialEq + Display`.
- `Pressable` accepts arbitrary children. Create a `let press = press_state();` in the component, pass `state: press`, and use `press.pick(INK, SKY, WHITE)` for idle, hovered and pressed colors.

The test backend supports `click`, `hover`, `press`, `release`, `drag` and `scroll`. These deliver a frame automatically. After external signal writes call `ui.frame()` and inspect its panic report. Desktop screen registration is a stand-in. Use `testing::mount` or `testing::mount_in` to exercise a view.

## Unity appearance and input

`Panel`, `Image`, `Button` and `PrimaryButton` accept a live `radius` in UI units. Buttons default to 1.5. Use zero for square corners. Set `tooltip` to a string or reactive text. Empty text disables the hint.

```rust
ui! {
    Row(gap: 2, align: Center) {
        Image(asset!("cover.png"), width: 12, height: 12, radius: 2)
        PrimaryButton("Play", radius: 3, tooltip: "Start the selected song", on_click: || play())
    }
}
```

`asset!` embeds PNG or JPEG data relative to the Rust source file. For a game sprite, pass a Unity Resources path or loaded sprite name directly. Give the image explicit dimensions. Failed lookups leave the image blank and log a warning. The backend owns decoded textures and releases them when the image changes or unmounts.

On Quest, clickable controls use the menu click signal when available. Hover haptics are handled by the game's VR input module. Drag deltas are in local UI units. Desktop tests can use `ui.take_feedback()` to inspect simulated hover and click events.

## Build for Android

Install the Android SDK with NDK 27.3.13750724, QPM2 and libclang. Ensure QPM2 is on PATH and set `ANDROID_NDK_HOME` to the NDK directory.

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk --version 3.5.4 --locked
cargo ndk -t arm64-v8a -p 29 build --locked --release -p counter
```

The output is `target/aarch64-linux-android/release/libcounter.so`. This is a native mod library. Packaging a QMOD and installing runtime dependencies are separate steps. Mirror the example's `setup` and `late_load` entry points when integrating a mod. Initialize on Unity's main thread. Use `Remote` for updates from workers. Retain a mount handle and call `unmount()` when removing an embedded view.

## Release checks

Run `./scripts/check-release.sh --desktop` for formatting, Clippy, debug and optimized tests, doctests, rustdoc and local crate packaging. The core package check uses the local macro crate until it is published. CI runs this subset. Run `./scripts/check-release.sh` with the Android prerequisites to also lint and build the ARM64 mod.

Before distribution, exercise both menus with each controller, check drag and scroll sensitivity, hide a pressed control, reopen the screen and perform a soft restart. Check logcat for errors and verify state and input recover. Verify the rounded corners, image clipping, hover hints, controller haptics and menu sounds on device. See the [roadmap and publication checklist](docs/superpowers/specs/2026-12-27-reactive-quest-design.md#6-milestones) for the remaining controls, naming and third-party license work.

The Rust code in this project is [MIT licensed](LICENSE). The three library crates have publishing disabled during the preview. See the [distribution review](docs/dependency-licenses.md) for the Android dependencies.
