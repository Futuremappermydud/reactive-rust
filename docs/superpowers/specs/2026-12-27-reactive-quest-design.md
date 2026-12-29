# Reactive UI for Quest mods, in Rust

Architecture, design and plan. Approved on 27 December 2026, with one addition: keep it as pure Rust as possible. Milestones 1 to 4 are done, and [section 6](#6-milestones) says where everything stands.

This is a Rust port of [ReactiveUI](https://reactiveui.beatleader.com/) for Beat Saber mods on Quest. You describe a screen once, in Rust, and it keeps itself up to date as your values change.

`reactive_quest` is a placeholder name (see [Decisions](#8-decisions)).

1. [Summary](#1-summary)
2. [What it looks like](#2-what-it-looks-like)
3. [Goals and limits](#3-goals-and-limits)
4. [Approaches](#4-approaches)
5. [Architecture](#5-architecture)
6. [Milestones](#6-milestones)
7. [Risks](#7-risks)
8. [Decisions](#8-decisions)
9. [Appendix: ReactiveUI to Rust](#appendix-reactiveui-to-rust)

## 1. Summary

- **Syntax:** a `ui!` macro that reads like calling functions with named arguments. Everything inside it is live: when a value changes, the one property that uses it updates.
- **State:** ReactiveUI's model. A screen is built once, changes are collected, and each one is delivered once per frame.
- **Pure Rust:** there's no C++ in the library or in your mod's build. It reaches the game through hooks and stock Unity components, with no custom C# classes, and calls BSML's menu functions directly from Rust.
- **Nothing new for players to install:** the library needs BSML and the Flamingo hook library. BSML is on the core mod list for Beat Saber 1.47.0, and it brings Flamingo with it.
- **Layout:** the same flexbox model, using Taffy, a layout engine written in Rust.
- **Testing:** the whole UI also runs on your computer, so most work needs no headset.
- **Plan:** 12 milestones. The first is a small headset test, because the two riskiest parts, input and speed, can't be proven from a desk.

What has been checked so far:

| Claim | Status |
|---|---|
| The syntax in section 2 can work | Checked. Every Rust sample compiles against a throwaway stand-in for the library, and 17 small behavior tests pass |
| Autocomplete works inside `ui!` | Checked with VS Code's rust-analyzer: 14 of 15 cases work. Section 2.17 describes the gap |
| The game classes and methods named here exist | Checked in the Rust bindings for Beat Saber 1.47.0 (`bs_cordl` v4700.3.0) |
| BSML's menu works without any C++ in the build | **Passed on headset.** All 5 menu buttons registered and called into Rust on Beat Saber 1.47.0 with BSML 0.7.1, including surviving an intentional panic |
| Milestone 1's test mod can be written in Rust alone | **Passed on headset.** Pure Rust, zero C++, all Milestone 1 checks passed (see [headset-proof.md](../../headset-proof.md)) |
| The state model in section 5.3 holds up | **Done.** 83 tests and 5 doc checks pass, including all review fixes |
| Nobody has built this already | I searched GitHub, crates.io and the web and found nothing. The one Rust mod with a UI that I found, `darth-maul-bsq-rust`, writes its UI in C++ |
| Our hooks for frames and pointer input work in the game | **Passed on headset.** `Canvas.SendPreWillRenderCanvases` (`skipped=0` in menu, song, and pause) and `EventTrigger.Execute` (plus vtable fallback) both work in pure Rust |
| It's fast enough on a headset | **Measured on headset.** 1,000 position writes in 0.053 ms, 1,000 color writes in 0.083 ms, 1,000 text measurements in 3.37 ms, 100 new labels in 4.24 ms, frame hook 3.5–5.0 µs |

## 2. What it looks like

The samples assume your mod already has its own types and functions, such as `Song` or `play(song)`.

### 2.1 A counter

In ReactiveUI today (the example from their docs, without the `using` lines):

```csharp
public class Counter : ReactiveComponent {
    protected override GameObject Construct() {
        var count = Remember(0);

        return new Layout {
            FlexController = {
                FlexDirection = FlexDirection.Column,
                AlignItems = Align.Center,
                JustifyContent = Justify.Center,
                Gap = 2.pt
            },

            Children = {
                new Label {
                    FontSize = 9f,
                    sText = count.Map(x => x.ToString())
                },

                new BsPrimaryTextButton {
                    Text = "+1",
                    OnClick = () => count.Value++
                }
            }
        }.Use();
    }
}
```

In Rust:

```rust
#[component]
fn Counter() -> impl View {
    let count = signal(0);

    ui! {
        Column(gap: 2, align: Center, justify: Center) {
            Label("{count}", font_size: 9)
            PrimaryButton("+1", on_click: || count += 1)
        }
    }
}
```

### 2.2 How `ui!` works

1. **`Name(value, prop: value) { children }` makes an element.** Values without a name come first. Everything after a colon is ordinary Rust.
2. **Everything is live.** When a signal changes, each property that reads it is worked out again, and nothing else is. That includes text: `"{count}"` updates itself.
3. **`if`, `for` and `match` work as they do in Rust**, and they're live too.
4. **Handlers start with `on_`** and take a closure.
5. **Upper case is an element, lower case is a view you already have**, such as `children` or `divider()`.

To read a signal, call it: `count()`. To change it, use `count.set(5)` or `count += 1`.

The macro also removes the usual Rust noise. It adds `move` to closures, lets `count += 1` work without `let mut`, and clones props and loop variables where they're used, so `song` can appear in two buttons.

### 2.3 A settings page

This is the example from ReactiveUI's "Coming from BSML" page. It takes 50 lines in BSML (markup plus code) and 72 in C# Reactive. Here it takes 15, plus a small enum for the languages.

```rust
#[component]
fn Settings() -> impl View {
    let menu_button = signal(true);
    let volume = signal(70.0);
    let language = signal(Language::Default);

    ui! {
        Column(gap: 1, width: 70) {
            Setting("Menu button enabled") { Toggle(menu_button) }
            Setting("Volume") { Slider(volume, range: 0.0..=100.0, step: 5) }
            Setting("Language") { Dropdown(language, options: Language::ALL) }
            Label("Volume is at {volume:.0}%", color: WHITE.alpha(0.5), margin: (3, 0, 0, 0))
        }
    }
}
```

Controls take the signal itself, so they read it and write it. There's no separate "value changed" handler to keep in step.

### 2.4 State

```rust
let price = signal(120);
let amount = signal(1);
let total = derived(move || price() * amount());

amount.set(2);                 // total is now 240
amount.set(2);                 // same value, so nothing happens
amount.update(|n| *n += 1);    // change it in place

effect(move || save_total(total()));              // runs now and after every change
amount.on_change(|n| println!("amount is {n}"));  // runs only after changes
```

`price()` gives you a copy. That's nothing for a number, but copying a list of 10,000 songs took 0.43 ms on a Mac, and a headset is slower. With each song behind an `Rc` it took 0.016 ms. You can also look at a value without copying it: `songs.with(|s| s.len())`.

A `Global` is one value for the whole mod. Gameplay code can read what the player picked in the menu:

```rust
static SPEED: Global<f32> = global(|| 1.0);

#[component]
fn SpeedPanel() -> impl View {
    ui! {
        Label("Speed: {SPEED:.1}x")
        Slider(&SPEED, range: 0.5..=2.0, step: 0.1)
    }
}

// Called from one of your gameplay hooks
fn song_speed() -> f32 {
    SPEED()
}
```

### 2.5 Your own components

A component is a function that returns a view. It runs once. Required props are positional, and optional ones have a default and are passed by name.

```rust
/// A labelled bar.
#[component]
fn StatBar(
    name: Text,
    value: Prop<f32>,
    #[default(100.0)] max: Prop<f32>,
    #[default(SKY)] color: Prop<Color>,
) -> impl View {
    ui! {
        Column(gap: 1) {
            Row(justify: SpaceBetween) {
                Label(name)
                Label("{value:.0} / {max:.0}", color: GRAY)
            }
            Panel(height: 2, radius: 1, color: INK) {
                Panel(width: (100.0 * value() / max()).pct(), height: 100.pct(), color: color)
            }
        }
    }
}

fn stats(accuracy: Signal<f32>, combo: Signal<u32>) -> impl View {
    ui! {
        StatBar("Accuracy", accuracy)
        StatBar("Energy", 62, color: RED)
        StatBar("Combo", combo() as f32, max: 500, grow: 1)
    }
}
```

`grow: 1` isn't declared by `StatBar`. Every element, including your own components, accepts the shared properties: size, margin, `grow`, `visible`, `alpha`, `scale`, `tooltip` and the handlers.

The type of a prop says what callers can pass:

| Prop type | Callers pass | Follows changes? |
|---|---|---|
| `Prop<f32>` | a value, a signal, or any expression | yes |
| `Text` | a string, a live string, or a signal | yes |
| `Signal<f32>` | a signal | yes, and your component can change it |
| `Callback`, `Callback<Song>` | a closure (the prop's name must start with `on_`) | |
| `Children` | the `{ … }` block | |
| anything else, such as `Song` | a value | no, it's taken once. Debug builds warn if the value came from a signal |

A component that wraps other elements:

```rust
#[component]
fn Card(title: Text, children: Children) -> impl View {
    ui! {
        Panel(color: INK, radius: 2, padding: 3, gap: 2) {
            Label(title, font_size: 5, style: Bold)
            children
        }
    }
}

fn now_playing(song: Signal<String>) -> impl View {
    ui! {
        Card("Now playing") {
            Label("{song}")
            Button("Skip", on_click: skip_song)
        }
    }
}
```

### 2.6 Showing, hiding and repeating

```rust
#[component]
fn SongRow(song: Song, #[default] on_pick: Callback<Song>) -> impl View {
    ui! {
        Row(gap: 2, align: Center, on_click: || on_pick(song)) {
            Image(song.cover, width: 6, height: 6)
            Label("{song.title}")
            Button("Play", on_click: || play(song))
        }
    }
}

#[component]
fn Results(songs: Signal<Vec<Song>>, loading: Signal<bool>) -> impl View {
    let picked = signal(None::<Song>);

    ui! {
        Column(gap: 2) {
            if loading() {
                Spinner()
            } else if songs().is_empty() {
                "No songs match your search."
            } else {
                for song in songs() {
                    SongRow(song, on_pick: |song| picked.set(Some(song)))
                }
            }

            if let Some(song) = picked() {
                Label("Picked: {song.title}")
                Button("Clear", on_click: || picked.set(None))
            }
        }
    }
}
```

What gets rebuilt:

- **`for`** rebuilds a row only when its own item changes. Rows that only moved are moved. There are no keys to manage, but items must be comparable (`PartialEq`).
- **`if`** rebuilds only when a different branch becomes active.
- **`if let` and `match`** rebuild when the value they look at changes.
- **`visible: false`** hides an element and frees its space without rebuilding it. `alpha: 0` hides it and keeps its space.

### 2.7 Buttons with your own look

`Button` and `PrimaryButton` look like the game's. For anything else, `Pressable` gives you the press behavior, sound and vibration, and you draw the rest.

```rust
#[component]
fn LikeButton(liked: Signal<bool>) -> impl View {
    let press = press_state();
    let color = animated(move || press.pick(INK, SKY, WHITE), 120.ms());
    let scale = animated(move || if liked() { 1.2 } else { 1.0 }, 300.ms().ease(OutBack));

    ui! {
        Pressable(state: press, on_click: || liked.toggle()) {
            Panel(color: color, scale: scale, radius: 3, padding: (2, 4)) {
                Image(asset!("heart.png"), color: if liked() { RED } else { GRAY })
            }
        }
    }
}
```

`press.pick(idle, hovered, pressed)` returns the one that applies right now. Any element can also take `on_hover`, `on_press`, `on_release`, `on_drag` and `on_scroll` directly.

### 2.8 Motion

`animated` gives you a value that glides to its target instead of jumping. Here is a hold-to-confirm button:

```rust
#[component]
fn HoldButton(text: Text, on_done: Callback) -> impl View {
    let held = signal(false);
    let fill = animated(move || if held() { 100.0 } else { 0.0 }, 1200.ms());

    fill.on_finish(move || if held() { on_done(); held.set(false) });

    ui! {
        Stack(
            height: 8,
            on_press: || held.set(true),
            on_release: || held.set(false),
            on_hover: |inside| if !inside { held.set(false) },
        ) {
            Panel(pin: Fill, color: INK, radius: 2)
            Panel(width: fill().pct(), height: 100.pct(), color: GREEN, radius: 2)
            Label(text, pin: Center)
        }
    }
}
```

`Stack` puts its children on top of each other, and `pin` attaches one to an edge, a corner, the center or the whole area.

A timeline plays several changes as one. It drives signals, so anything that reads them moves along:

```rust
fn welcome() -> impl View {
    let alpha = signal(0.0);
    let slide = signal(-10.0);

    let intro = timeline()
        .then(alpha.tween(0.0..1.0, 200.ms()))
        .with(slide.tween(-10.0..0.0, 300.ms().ease(OutBack)));

    intro.play();

    ui! {
        Panel(alpha: alpha, x: slide, color: INK) {
            Label("Welcome back!")
            Button("Again", on_click: || intro.play())
        }
    }
}
```

### 2.9 Long lists

`for` builds every row. `List` builds only the rows you can see and recycles them as you scroll, so ten thousand songs need no more rows than a dozen.

```rust
#[component]
fn SongBrowser(songs: Signal<Vec<Song>>) -> impl View {
    let search = signal(String::new());
    let picked = signal(None);
    let position = scroll();

    ui! {
        Column(gap: 2, grow: 1) {
            TextField(search, placeholder: "Search")
            Row(gap: 1, grow: 1) {
                List(
                    matching(songs(), &search()),
                    row_height: 8, selected: picked, scroll: position, grow: 1,
                ) |song, row| {
                    Row(gap: 2, align: Center, on_click: || picked.set(Some(song()))) {
                        Image(song().cover, width: 6)
                        Label("{song().title}", color: if row.selected() { SKY } else { WHITE })
                    }
                }
                Scrollbar(position)
            }
        }
    }
}
```

Because rows are recycled, `song` is a signal here: the row stays and the song under it changes. The selection belongs to the song, not the row, so it survives scrolling. Give `selected` a signal holding a `Vec` to allow several.

### 2.10 Dialogs

```rust
fn delete_button() -> impl View {
    let asking = signal(false);

    ui! {
        Button("Delete replay", on_click: || asking.set(true))

        Modal(open: asking, padding: 4, gap: 3) {
            Label("Delete this replay?")
            Row(gap: 2) {
                Button("Keep it", on_click: || asking.set(false))
                PrimaryButton("Delete", on_click: || { delete_replay(); asking.set(false) })
            }
        }
    }
}
```

### 2.11 Loading and background work

`load` runs an async function that returns a `Result`, and gives you a value to `match` on. It starts over when a signal it read changes, pauses while its screen is closed, and stops when its component goes away.

```rust
#[component]
fn Leaderboard(map: Prop<MapId>) -> impl View {
    let scores = load(move || fetch_scores(map()));

    ui! {
        match scores() {
            Pending => Spinner()
            Ready(scores) => Column(gap: 1) {
                for score in scores {
                    Label("#{score.rank} {score.player}: {score.points}")
                }
            }
            Failed(why) => Label("Couldn't load scores: {why}", color: RED)
        }
    }
}
```

`spawn` replaces coroutines. Other threads can't touch a signal, which the compiler enforces, but they can send to one:

```rust
let left = signal(3);
spawn(async move {
    while left() > 0 {
        sleep(1.sec()).await;
        left.update(|n| *n -= 1);
    }
});

let progress = signal(0);
let remote = progress.remote();
std::thread::spawn(move || {
    for i in 0..=100 {
        index_song(i);
        remote.set(i as i32);    // shows up on the next frame
    }
});
```

### 2.12 Layout

Plain numbers are the game's UI units. `50.pct()` is a share of the parent, and `grow: 1` takes what's left. `Grid` is a bonus that comes with Taffy.

```rust
fn layout() -> impl View {
    ui! {
        Row(gap: 2, width: 100.pct()) {
            Panel(width: 30, color: INK) { "Fixed" }
            Panel(grow: 1, color: INK) { "Takes what's left" }
            Panel(width: 25.pct(), color: INK) { "A quarter" }
        }
        Grid(columns: 4, gap: 1) {
            for color in PALETTE {
                Panel(height: 8, color: color, radius: 1)
            }
        }
    }
}
```

When flexbox doesn't fit, write your own rule. This is the ring from ReactiveUI's docs. It takes 135 lines there, because every layout does its own bookkeeping, and 17 here:

```rust
struct Ring { radius: f32 }

impl LayoutRule for Ring {
    fn arrange(&self, space: Space, items: &mut [Item]) -> Size {
        let turn = std::f32::consts::TAU / items.len() as f32;

        for (i, item) in items.iter_mut().enumerate() {
            let size = item.measure(space);
            let (sin, cos) = (turn * i as f32).sin_cos();
            item.place(
                self.radius * sin - size.width / 2.0,
                -self.radius * cos - size.height / 2.0,
            );
        }
        fit(items)
    }
}

fn clock(radius: Signal<f32>) -> impl View {
    ui! {
        Custom(Ring { radius: radius() }) {
            for n in 1..=12 {
                Label(n)
            }
        }
    }
}
```

`fit` moves the items so that the box around them starts at zero, and returns its size.

### 2.13 Putting it in the game

A whole mod, apart from the usual `setup` function:

```rust
use reactive_quest::prelude::*;

#[unsafe(no_mangle)]
extern "C" fn late_load() {
    reactive_quest::init();

    Screen::new("Counter", || ui! { Counter() })
        .add_to_mod_menu("Count things, in VR");
}
```

Other places to put a UI:

```rust
// A screen with side panels
Screen::new("Song Tools", move || ui! { SongBrowser(songs) })
    .left(|| ui! { Settings() })
    .right(|| ui! { "Pick a song" })
    .add_to_mod_menu("Find and sort songs");

// A tab next to the song list
SetupTab::new("Speed", || ui! { SpeedPanel() }).add();

// A panel floating in the world
Floating::new(60.0, 40.0, || ui! { SpeedPanel() }).at(0.0, 1.5, 2.0).show();

// Inside any UI object the game already has
let badge = mount(existing, || ui! { Label("New!", color: RED) });
badge.unmount();

// A screen you open yourself, for example from a button
let details = Screen::new("Details", || ui! { "More about this song" });
details.open();
```

It works the other way round too. `Raw` puts Unity objects you made yourself inside a UI:

```rust
fn with_my_own_object() -> impl View {
    ui! {
        Panel(padding: 2) {
            Raw(|parent| build_my_thing(parent), width: 20, height: 10)
        }
    }
}
```

### 2.14 Testing without a headset

```rust
use reactive_quest::testing;

#[test]
fn counts_up() {
    let ui = testing::mount(|| ui! { Counter() });

    ui.find("+1").click();
    ui.find("+1").click();

    assert!(ui.has_text("2"));
}
```

### 2.15 Without the macro

`ui!` only writes builder calls for you. You can write them yourself, and mix both styles:

```rust
let mut count = signal(0);

Column::new()
    .gap(2)
    .align(Center)
    .children(views![
        Label::new(move || format!("{count}")).font_size(9),
        PrimaryButton::new("+1").on_click(move || count += 1),
    ])
```

### 2.16 When you make a mistake

These are real compiler messages from the stand-in, shortened.

A misspelled property:

```text
error: no method named `fontsize` found for struct `Label`
4 |     Label("Hi", fontsize: 9)
  |                 ^^^^^^^^
help: there is a method `font_size` with a similar name
```

A plain variable that can't update anything:

```text
error: `{integer}` is not a signal, so changing it here would never update the UI
4 |     Button("+1", on_click: || clicks += 1)
  |                               ^^^^^^ changed here
  = note: make it a signal: `let name = signal(..);`
```

The wrong kind of value:

```text
error: `Signal<bool>` does not fit a property of type `f32`
4 |     Label("Hi", font_size: on)
  |                 ---------  ^^ expected `f32`, or a signal or closure that gives one
```

### 2.17 Rough edges

The main trap is reading a signal in a component's body, outside `ui!`. That reads it once, so it never updates:

```rust
#[component]
fn LikeLabel(liked: Signal<bool>) -> impl View {
    let stale = if liked() { "Liked" } else { "Like" };                   // never changes
    let fresh = derived(move || if liked() { "Liked" } else { "Like" });  // follows `liked`

    ui! {
        Label(stale)
        Label(fresh)
    }
}
```

It compiles and looks right at first, so debug builds log a warning that names the line. If you do want to read it once, `liked.peek()` says so. Handlers aren't affected, because they read the value when they run.

The rest:

- `rustfmt` leaves the inside of `ui!` alone (tested), so you format it by hand. It does format the builder style.
- Autocomplete works inside `ui!`, but property names need help from the macro. A small addition to the stand-in made them show up. One gap is left: while you type a component's second unnamed value, it suggests properties instead of your variables.
- The macro clones props and names bound inside `ui!`. A plain local, such as a `String` you made with `let`, still moves into the first closure that uses it. Clone it or put it in a signal.
- When an item in a `for` changes, its row is built again, so anything the row itself remembered starts over. Keep such state in the item, or in a signal outside the loop.
- Outside `ui!` it's ordinary Rust, so you write `move` yourself, and `count += 1` needs `let mut count`.
- It needs nightly Rust, as the game bindings already do.
- There's no hot reload. ReactiveUI doesn't have it either.

## 3. Goals and limits

**Goals**

- As pure Rust as possible. C++ is a last resort, and only after we've talked about it.
- Everything a ReactiveUI user can do, with shorter code. The [appendix](#appendix-reactiveui-to-rust) lists it feature by feature.
- A modder who knows a little Rust gets a working menu from the template without reading about Unity.
- Mistakes show up as compiler errors or clear log messages, not as a screen that quietly stops updating.
- Several mods can use different versions of the library at the same time.

**Not in 1.0**

- PC support. ReactiveUI covers it.
- Reading BSML or C# Reactive files.
- Older game versions. 1.0 supports one: the newest with Rust bindings, today 1.47.0.
- Saving settings to disk. An `effect` that calls your own save function does it.
- Hot reload, a live preview window, spring animations and images loaded from the web. These are good candidates for later.

**What would make this a failure even if it works**

- A mistake in someone's UI code crashes the game.
- Players notice dropped frames in menus or, worse, during a song.
- Players have to go and find something extra to install.

## 4. Approaches

You approved these picks with the rest of the design.

### 4.1 Syntax

| Way | For | Against |
|---|---|---|
| Builder methods only | No macro. `rustfmt` and autocomplete just work | Noisy, and every live value needs a hand-written `move \|\|`. Forget one and the UI silently stops updating |
| Markup, like `<Label size=9 />` | Familiar to BSML users | Closing tags, and a second language inside your Rust |
| **Function-like `ui!` (chosen)** | Short, live by default, and it's only builder calls underneath | `rustfmt` skips it, and autocomplete needs help from the macro |

### 4.2 Reaching the game

ReactiveUI declares its own C# classes to receive frame and pointer events. In Rust, that's the hard part.

| Way | For | Against |
|---|---|---|
| **Hooks and stock Unity components (chosen)** | Pure Rust, nothing extra to install, and nothing registered that could clash between mods | Not proven until milestone 1 |
| C++ shim over `custom-types`, as `lapiz_rs` does | Real C# classes, closest to ReactiveUI. `custom-types` is a core mod too | Every mod's build compiles C++ against downloaded headers |
| `merge-rs`, C# classes in pure Rust | The nicest option in the long run | Players would need the Merge mod, which has no release and isn't in the mod index |
| Generate BSML from Rust | Quickest start | Not reactive, and its buttons call methods on a C# object, which Rust can't define by itself |

**The C++ shim is the last resort.** The hooks have two fallbacks that are also pure Rust (section 5.7), and those come first. If C++ were ever needed, only the layer that talks to Unity would change. Everything in section 2 would stay as it is.

### 4.3 State

- **Signals, built once (chosen).** This is ReactiveUI's model: a change touches only the properties that read it.
- **Re-run and compare**, as React does. More work on every change, on a headset that has little to spare.
- **Redraw every frame**, as egui does. That fits poorly with Unity, where every element is a lasting object.

I'd write the signal engine rather than wrap an existing one. It's the heart of the library, and it has to deliver once per frame at an exact moment.

### 4.4 Layout

- **Taffy (chosen).** Pure Rust, MIT, released this month, and it adds grids.
- **Yoga**, which ReactiveUI uses. It's C++, on PC it ships as a separate mod, and the Rust wrapper was last updated in January 2025.
- **Unity's layout groups**, which BSML uses. They can't wrap items of different sizes.

## 5. Architecture

### 5.1 Crates

| Crate | What it does | Depends on | Ships through |
|---|---|---|---|
| `reactive_quest_macros` | `ui!` and `#[component]` | `syn` | crates.io |
| `reactive_quest_core` | State, elements, layout, animation, async and the test backend. Knows nothing about Beat Saber | Taffy | crates.io |
| `reactive_quest` | The Unity backend, hooks, screens, BSML's menu and the game's look. Re-exports the rest, so it's the only one you import | the two above, `bs_cordl`, `quest_hook` | git tag |

`reactive_quest` can't go on crates.io, because it doesn't accept crates that depend on git repositories, and `bs_cordl` and `quest_hook` are only on git.

The repository also holds `gallery/` (a mod that shows every element), `template/` (a starter project) and `book/` (the guide).

### 5.2 One frame

```text
Unity:  Update ─▶ LateUpdate ─▶ [our hook] ─▶ Unity rebuilds canvases ─▶ draw
                                    │
   1. Check each root: destroyed? hidden? resized?
   2. Take in updates from other threads, then run async tasks that are ready
   3. Move animations forward
   4. Repeat until nothing is left to do:
        run the properties and effects whose signals changed
        lay out the parts that need it, and write the rectangles that moved
```

The hook sits on `Canvas.SendPreWillRenderCanvases`, the event ReactiveUI uses, so a change made in `Update` shows in the same frame. The game can fire that event more than once in a frame. That's fine, because the second time there's usually nothing left to do. The loop has ReactiveUI's limits, 100 rounds and 100,000 deliveries per frame. After that it logs which signals keep changing each other, and the rest waits for the next frame.

Animations use unscaled time, so they still move when the game is paused.

### 5.3 State

- **Signals** live in slots owned by a scope. `Signal<T>` is a small copyable key that can't leave the main thread.
- **Links are automatic.** Reading a signal inside a property, `derived` or `effect` records the link. While a component's body runs there's nothing to link to, so debug builds warn about the read (2.17).
- **Writing** compares first. If the value is the same, nothing happens. Otherwise its readers are marked, and nothing runs until the frame step.
- **Each reader runs once per round** with the latest values, however many of its inputs changed. A `derived` value passes the change on only if its result is different.
- **Scopes** form a tree: a component, an `if` branch, a row. When one goes away, its signals, effects, timers, tasks and objects go with it.
- **Anything made outside a component**, such as in `late_load`, belongs to the mod. It always runs, and it lives until the game closes.
- **Using a signal after its scope is gone** is a bug in the mod. It panics, naming the line that created the signal, and the panic is contained (5.9).
- **Globals and the inbox for other threads** belong to the running UI, not to the process, so desktop tests can run in parallel. The stand-in got this wrong at first, and a test caught it. Writing `const` instead of `static` for a `Global` is an easy mistake, so that doesn't compile.

### 5.4 Elements and the backend

`ui!` becomes builder calls. A fixed property is set once. A live one becomes an effect that sets only that property. Children are stored behind one type, `AnyView`, which keeps Rust's types, build times and error messages short.

The core reaches the outside world through one small trait. The game implements it with Unity objects, and tests implement it with a plain tree:

```rust
pub trait Backend: 'static {
    type Node: Clone + 'static;

    fn create(&mut self, kind: NodeKind, parent: &Self::Node, index: usize) -> Self::Node;
    fn move_to(&mut self, node: &Self::Node, index: usize);
    fn destroy(&mut self, node: &Self::Node);
    fn is_alive(&self, node: &Self::Node) -> bool;

    /// Text, color, sprite, alpha and so on, one change at a time.
    fn set(&mut self, node: &Self::Node, change: Change);
    /// Where layout put it.
    fn place(&mut self, node: &Self::Node, rect: Rect);
    fn measure_text(&mut self, text: &TextSpec, max_width: Option<f32>) -> Size;

    /// Click sound and vibration.
    fn feedback(&mut self, kind: Feedback);
}
```

In the game, elements become:

| Element | Unity components |
|---|---|
| every element | `GameObject`, `RectTransform` |
| `Panel`, `Image` | `HMUI.ImageView`, which curves with the screen and draws gradients |
| `Label` | `HMUI.CurvedTextMeshPro` |
| `ScrollArea`, `List` | `RectMask2D` |
| anything with a handler | `EventTrigger`, plus `HMUI.Touchable` if there's no image to hit |

Buttons, toggles and sliders are built from these parts rather than cloned from the game's own menus. That's more work up front, but a game update that rearranges a menu can't break them.

Some details that are easy to miss:

- Panels use the game's no-glow material, and labels use the font from the game's own menus. BSML exports a function for each, so we don't have to search the running game for them.
- `asset!("heart.png")` puts a file from the mod's `assets` folder into the binary. It's decoded the first time it's shown.
- A `Modal` is placed last in its screen wherever you write it, so it covers everything. A `Touchable` behind it blocks the rest.

### 5.5 Layout

- Each root has one Taffy tree. A panel whose size is fixed is a boundary: changes inside it don't lay out anything outside.
- Taffy's defaults follow the web, so ours are changed to match ReactiveUI: items don't shrink and have no automatic minimum size.
- One difference is on purpose. ReactiveUI's containers are rows unless told otherwise. Here `Row` and `Column` say it by name, and anything else that holds children, such as `Panel` or `Modal`, stacks them downward.
- Taffy also rounds every size to a whole number. That has to be off, because one unit is large on Beat Saber's screens.
- Text is measured with `TMP_Text.GetPreferredValues`, and results are cached by text, style and width. On the desktop, tests use a fixed width per character.
- A custom `LayoutRule` is a single item to its parent, and it lays out its own children inside, as in ReactiveUI. If its element ends up larger than the rule asked for, the result is centered.

### 5.6 Lists

- **`for`** matches old rows to new items by equality, so there are no keys. Matched rows move, new items get a new row, and leftover rows are removed.
- **`List`** makes enough rows to fill the view, plus one above and one below. When a row scrolls out at one end, it moves to the other end and gets the next item.
- Rows in a `List` all have the same height, as in ReactiveUI's `Table`, so finding the rows for a scroll position is simple arithmetic.
- The selection is stored as items. The library never changes it on its own, so sorting and filtering don't lose it.

### 5.7 Pointer input

1. An element with a handler gets Unity's stock `EventTrigger` component. It receives every pointer event and passes each one to its own method, `Execute`. That's from Unity's public source, and milestone 1 confirms it in the game.
2. We hook `Execute`. If the `EventTrigger` is one of ours, we handle the event. Otherwise the original runs.
3. The event becomes a Rust one, with a position in the element's own coordinates.
4. Handlers run right away, but they only write signals. The tree changes in the next frame step, never halfway through an event.
5. A scroll that nobody handles goes up our tree to the nearest `ScrollArea` or `List`.
6. If an element is hidden or removed during a press, we send the release and leave events ourselves, so nothing gets stuck.

**Proven in milestone 1:** Hooking `EventTrigger.Execute` (244 bytes) works cleanly in pure Rust and delivers every pointer event with exact `local` coordinates (`InverseTransformPoint(worldPosition)`). Filter `EventTriggerType` to pointer events and check `event.is_null()` before casting to `PointerEventData`, because Unity also passes non-pointer/null `BaseEventData` events through `Execute`. Method-table replacement across `0..vtable_count` (interface slots 4–14 and class slots 21–35) also passed and remains a pure-Rust fallback if a future game update ever shrinks `Execute`.

### 5.8 Screens and menus

- **`Screen`** creates a plain `HMUI.ViewController` for each panel and presents it on the flow coordinator that's active. A hook on the back button closes it, and the title and side panels it replaced come back. BSML exports functions that make the view controller and find the coordinator. They work once the main menu exists.
- **Title and back button** are set right after presenting. BSML clears the title and hides the back button for every screen it doesn't know. In 1.47.0, `set_showBackButton(true)` only updates the backing field, so also call `flow._screenSystem.SetBackButton(true, true)` immediately after presenting.
- **Closing a screen keeps it.** A screen is built the first time it opens. When it closes, the last changes are delivered and then it sleeps: its signals keep their values, its tasks pause and nothing in it runs. When it opens again, it catches up in one frame. ReactiveUI pauses coroutines in the same way.
- **`Floating`** makes its own canvas in the world, with the game's curve settings and pointer raycaster. The raycaster's `_physicsRaycaster` field has to be filled in by hand, and BSML exports a function that returns the right one.
- **`mount`** builds inside any existing UI object.
- `mount` and `Floating::show` return a handle. Calling `unmount()` removes the UI, and dropping the handle does nothing.
- **`add_to_mod_menu` and `SetupTab`** go through BSML, because players already look for mods there: 23 of the 43 mods listed for game version 1.45.3 depend on it. BSML has only a C++ interface, and we call it from Rust. Text goes over as a pointer and a length. The callback is a C++ `std::function`, so we build one in Rust: a 48-byte object that points to our closure and a small table of functions.
- **The layout of that object matters.** On Android the pointer sits at byte 32, on a Mac at byte 24. A compile-time check guards ours, and a script compares it with the NDK's whenever we update.
- Rust can create the link to `libbsml.so` itself (`raw-dylib`), so building a mod doesn't need BSML's files. Rust still marks that feature as incomplete. If it causes trouble, we link against the library that `qpm2` downloads.

### 5.9 Not crashing the game

- **Garbage collection:** we hold Unity objects through `SafePtr`, which keeps them alive. A plain `Gc` pointer doesn't.
- **Destroyed objects:** using one can end the process, and Rust can't catch that. So the first step of every frame checks that each root still exists, and a destroyed root takes its scope with it. Handles check too, before they touch anything.
- **Soft restarts:** some settings make the game rebuild all its menus. The library keeps your `Screen` definitions and builds them again when the new menu appears. `Global` values survive.
- **Panics:** component bodies, properties, handlers and tasks each run inside a catch. A panic is logged with the component's name, that component turns into a small error card, and the rest keeps working. Each hook has one more catch around our own code, because a panic that leaves a hook ends the game. The game's original function runs outside that catch, because a C# exception that meets it ends the game too. This needs `panic = "unwind"` in the mod's build settings. The template sets it, and `init()` warns if it's missing.
- **Game errors:** C# exceptions come back from the bindings as `Err`. Handlers may return a `Result`, and errors are logged.

### 5.10 Async and other threads

A small executor runs in step 2 of the frame, on the main thread. A task belongs to the scope that started it: it pauses while its screen is closed, and it's dropped with the scope. Work that must go on regardless, such as a download, starts outside a component.

For network and file work, a mod can use Tokio or plain threads and send results back with `remote()`. An update that arrives after its signal is gone is ignored.

The compiler keeps a `Signal` on the main thread. It can't do that for a `Global`, because every thread can see a `static`. Using one on the wrong thread panics, with a message that points to `remote()`.

### 5.11 Several mods at once

Rust has no stable binary format, so mods can't practically share one copy of a Rust library the way they share C++ ones. Each mod contains its own. That's safe here: each copy installs its own hooks on the same functions, which Flamingo allows, and reacts only to its own objects. Nothing is registered under a shared name, so different versions can't clash.

### 5.12 Speed

Two facts shape this. Every call into the game goes through il2cpp's general-purpose call function, so calls add up. And creating objects is slow: ReactiveUI's authors measured 224 ms to create 1,000 labels on a desktop PC.

So the library writes only values that changed, recycles list rows and puts closed screens to sleep. If big screens still stutter when they first open, milestone 10 adds building them over several frames.

Targets, confirmed by milestone 1's headset measurements (1,000 position writes in 0.053 ms, 1,000 color writes in 0.083 ms, 1,000 text measurements in 3.37 ms, 100 new labels in 4.24 ms, idle frame hook 3.5–5.0 µs):

| Situation | Library's time per frame |
|---|---|
| A screen is open and nothing changes | under 0.1 ms |
| 50 properties animating | under 1 ms |
| During a song, with no UI open | too small to measure |

At 90 Hz a whole frame is 11 ms, and the game needs most of it.

### 5.13 Testing

- **On the desktop:** the core and your own components run under `cargo test`. Tests move time by hand (`ui.advance(1.sec())`), so animations and loading can be checked exactly.
- **Compiler messages** are pinned by tests, so an upgrade can't quietly make them worse.
- **In the game:** the gallery has a self-test page that runs the checks from section 6 and writes the results to the log. After a game update, that page shows what broke.

## 6. Milestones

There are no dates, because I don't know how much time you have for this.

**Where it stands on 29 December 2026**

| Milestone | Status |
|---|---|
| 1 Headset proof | **Done.** All checks passed on Beat Saber 1.47.0 (Steam Frame / Lepton 14). Results in [headset-proof.md](../../headset-proof.md). Branch `headset-proof` |
| 2 State engine | **Done.** All review findings fixed, 83 tests + 5 doc checks pass, compiles for Quest. Branch `state-engine` |
| 3 Syntax | **Done.** `ui!`, `#[component]`, builder style, `Backend` + `testing`, basic elements, diagnostics tests, debug read warnings, and 12 `rust-analyzer` LSP autocomplete checks pass. Branch `state-engine` |
| 4 Layout | **Done.** Taffy with ReactiveUI defaults, units, `Grid`, `Stack`/`Pin`, cached text measurement, fixed-size boundaries, and `Custom(LayoutRule)` with `fit` pass. Branch `state-engine` |
| 5 First UI in the game | **Done** (code + live headset verified; crates.io publish & author outreach pending). Branch `state-engine` |
| 6 Screens and staying alive | **Done.** `Screen` (with `.left()`/`.right()` & stacked Back-button restoration), `Floating`, `SetupTab`, `mount`/`MountHandle`, `Raw`, scope pause/resume, component error cards, scroll passthrough, zero-TLS Android logging, and live side-by-side multi-mod verification on Beat Saber 1.47.0. Branch `state-engine` |
| 7 Controls | **In progress.** `Pressable`, `Toggle`, `Slider`, `Dropdown`, `Setting`, `TextField` with a keyboard, `ColorPicker`, `ScrollArea`, `Scrollbar`, `Modal`, `Spinner`, tooltips and click/hover feedback are written and pass on desktop; not yet tested on a headset. Branch `state-engine` |
| 8 to 12 | Not started |

**Next:**

1. Test the Milestone 7 controls on a headset, with either hand, using the three menus of the example mod.
2. Write the plan for Milestone 8.

```text
1 Headset proof ────────────────┐
                                ├─▶ 5 First UI ─▶ 6 Screens ─▶ 7 Controls ─▶ 8 Motion
2 State ─▶ 3 Syntax ─▶ 4 Layout ┘                                               │
                                                                                ▼
                    12 Publish ◀─ 11 Docs and beta ◀─ 10 Gallery and speed ◀─ 9 Lists
```

Milestones 2 to 4 need no headset and don't depend on how milestone 1 turns out, so both tracks can start on the same day. Both have a step-by-step plan: [milestone 1](../plans/2026-12-27-headset-proof.md) and [milestone 2](../plans/2026-12-27-state-engine.md).

### 1. Prove it on a headset

**Build:** one small throwaway mod, without the library. It hooks the frame event, puts one label and one `EventTrigger` box on a plain view controller, and opens it from BSML's mod menu. All of it is Rust.

**Done when:**
- A button in BSML's mod menu calls into Rust and opens the view.
- Enter, leave, press, release, drag and scroll are logged from both controllers.
- The frame hook doesn't miss a frame in the menu, during a song or on the pause screen.
- It survives 20 rounds of opening and closing, and one soft restart.
- A panic on purpose in a button's callback is logged, and the game goes on.
- The cost of 1,000 position writes, 1,000 color writes, 1,000 text measurements and 100 new labels is written down.

**Decides:** which of the pure Rust ways in section 5.7 handles input. The measurements set the speed targets.

**Status:** done. All checks passed on Beat Saber 1.47.0 (Steam Frame / Lepton 14); see [headset-proof.md](../../headset-proof.md).

**Fixed before and during the headset test:**
- [x] Take out the second way in section 5.7, the hooks on `OnPointerEnter` and the rest (12 bytes long; hooking overwrites the next method).
- [x] Make the method-table fallback replace all matching entries across `0..vtable_count` (including interface slots 4 to 20).
- [x] Log `InitializePotentialDrag`, `BeginDrag`, `EndDrag` and `Drop` by name, and guard null/non-pointer `BaseEventData` in `Execute`.
- [x] Save the full log to `proof.log` in the README (with `/proof.log` in `.gitignore`) and note the BSML 0.7.1 requirement.
- [x] Handle an unreadable scene name, clicks during transitions, a missing main flow coordinator, and `OnDrag` log spam.
- [x] Show the back button via `flow._screenSystem.SetBackButton(true, true)` and soft-restart via `MainFlowCoordinator._menuTransitionsHelper`.
- [x] Correct section 5.7 and the mod's plan, and record all results in [headset-proof.md](../../headset-proof.md).

**You need:** a headset with modded Beat Saber 1.47.0, `adb`, `qpm2`, `cargo-ndk`, an Android NDK, and the Rust version the bindings are pinned to (`nightly-2026-08-13`, with its Android target). Build `quest_hook` with its `flamingo` and `il2cpp_v39` features instead of its defaults.

### 2. State engine

**Build:** signals, `derived`, `effect`, `on_change`, scopes, `Global`, `remote` and the once-per-frame delivery.

**Done when:** tests cover values with several inputs updating once, equal writes being ignored, effects that write signals, endless loops being cut off, updates from other threads, and nothing left behind after a scope goes away.

**Status:** done. Everything under "Done when" and all review findings have tests. All 83 tests and 5 doc checks pass, and it compiles for the Quest.

**Review findings fixed:**
- [x] Derived cycles and global-init cycles panic cleanly with `"reads itself"` instead of overflowing the stack, while cleanups still see the old value across a `contain` wall.
- [x] Readers link before panicking (without self-links) so they recover once a loop ends.
- [x] Effects bring their marked enclosing owners up to date outermost-first before running, and `MAX_DELIVERIES` uses `>=`.
- [x] `update` notifies readers even if the closure panics halfway (but not if borrowing failed).
- [x] `Scope` is `!Send` (`PhantomData<*const ()>`), verified by a compile-fail doctest.
- [x] Long chains: `Check` traversal is iterative (handles 2,000+ evaluated chains on a 1 MB stack), and nested `Dirty` calls panic cleanly at `MAX_DEPTH` without leaving stuck effects.
- [x] Panic-hook re-entrancy (`add`/`on_cleanup`), `update`-in-`update` messages, `const` `Global` drop check, derived closure drop inside `contain`, `untracked` drop in `set`, panicking panic payloads, and derived panic `made_at` attribution are all fixed and tested.

### 3. Syntax

**Build:** `ui!`, `#[component]`, the builder style, the test backend, and the basic elements: containers, `Label`, `Image`, `Button` and `PrimaryButton`.

**Done when:**
- [x] Every sample in section 2 that doesn't need the game or milestones 7 to 9 runs under `cargo test`.
- [x] Each message in section 2.16 has a test, so it can't quietly get worse.
- [x] Typing `Label("Hi", fo` in VS Code offers `font_size`. `scripts/check-autocomplete.py` checks this and 11 other cases against `rust-analyzer`, so they can't quietly break.
- [x] Reading a signal in a component's body logs the warning from section 2.17.

**Status:** done. Plan: [milestone 3](../plans/2026-12-27-syntax.md).

### 4. Layout

**Build:** Taffy with ReactiveUI's defaults, units, grids, pinning and `LayoutRule`.

**Done when:**
- [x] The examples on ReactiveUI's layout pages (including `Row`, `Column`, `Grid`, `Stack`/`Pin`, and `Custom(Ring)` with `fit`) give the expected rectangles.
- [x] Changing one item in a fixed-size panel lays out only that panel.

**Status:** done. Plan: [milestone 4](../plans/2026-12-27-layout.md).

### 5. First UI in the game → `v0.1.0`

**Build:** the Unity side of the basic elements from milestone 3, plus pointer input.

**Done when:**
- [x] The counter from section 2.1 runs in the headset, from the same source file that passes the desktop test in section 2.14 (`examples/counter/src/lib.rs`, verified live on Beat Saber `1.47.0_38915` on Steam Frame / Lepton 14: `"0"` → `"1"` → `"2"` → `"3"` with centered `160×80` layout, Back button, and state preserved across close/reopen).
- [ ] The final name is chosen, because renaming gets harder once people use it. Publishing `0.1.0` of the core and macros claims it on crates.io.
- [ ] ReactiveUI's authors know about the port, and the maintainers of dependencies without a license have been asked for one (both under milestone 12). Their answers may take a while, so ask early.

**Status:** code and headset verification done; crates.io publish and maintainer outreach remain human actions. Plan: [milestone 5](../plans/2026-12-27-first-ui.md).

### 6. Screens and staying alive

**Build:** `Screen`, `Floating`, `mount`, `Raw`, BSML's menu and tab, error cards and recovery from soft restarts.

**Done when:**
- [x] Opening and closing a screen 1,000 times leaves memory and object counts flat (verified live on Beat Saber `1.47.0_38915` with left/right side panels: `delta_live=0`, `delta_roots=0`, `delta_gos=0` across 1,000 cycles in 0.73 s).
- [x] A screen that's closed and opened again keeps its state and shows the latest values (`Scope::pause`/`resume` verified by desktop test and live Beat Saber `Counter` close/reopen).
- [x] A panic inside a component shows an error card, and the game carries on (verified by desktop tests and live on Beat Saber 1.47.0: `Exploder error: intentional boom` card shown while `HealthySibling` and `Raw` child kept working).
- [x] A UI mounted inside one of the game's own scrolling lists doesn't stop that list from scrolling (verified live on Beat Saber 1.47.0: `ExecuteEvents::ExecuteHierarchy` forwarded scroll from `RQ_PrimaryButton` to parent `ScrollRect`, scrolling `1.0000` → `0.6875`, plus live `HMUI.ScrollView` mount/unmount).
- [x] Two mods built with different versions of the library work side by side (verified live on Beat Saber 1.47.0 with `libcounter.so` `0.0.0` + `libm6_probe.so` `0.1.99` loaded simultaneously after replacing `tracing-subscriber` with a zero-TLS `__android_log_write` logger to stay well below Android bionic's 128 `pthread_key_t` limit).

**Status:** done. Plan: [milestone 6](../plans/2026-12-27-screens.md).

### 7. Controls → `v0.2.0`

**Build:** `Pressable`, `Toggle`, `Slider`, `Dropdown`, `Setting`, `TextField` with a keyboard, `ColorPicker`, `ScrollArea`, `Scrollbar`, `Modal`, `Spinner` and tooltips, with sound and vibration.

**Done when:** the settings page from section 2.3 looks and feels right next to the game's own settings, and every control works with either hand.

**Status:** in progress.
- [x] `Pressable`, `Toggle`, `Slider`, `Dropdown` and `Setting`, with desktop tests.
- [x] Tooltips, rounded corners, embedded images, and click and hover feedback. The Android mod builds with them.
- [x] `TextField` with a keyboard, `ColorPicker`, `ScrollArea`, `Scrollbar`, `Modal` and `Spinner`, with desktop tests. The Android mod builds with them.
- [ ] All of the above checked on a headset, with either hand. New since the last headset test: clipping with `RectMask2D`, dialogs over the curved screen, the spinner, the scroll speed, and a pivot in the middle of every element instead of its top left corner.

From here on, people can build real settings pages.

### 8. Motion and async

**Build:** `animated`, `smooth`, easing, `timeline`, `spawn`, `sleep` and `load`.

**Done when:** the samples in sections 2.7, 2.8 and 2.11 run in the headset. A task pauses when its screen closes, carries on when it opens again, and is dropped when its component goes away.

### 9. Long lists → `v0.3.0`

**Build:** `List` with recycled rows, selection and scrolling.

**Done when:** 10,000 songs scroll without a dropped frame at the headset's refresh rate, and only the visible rows exist.

### 10. Gallery and speed → `v0.4.0`

**Build:** the gallery mod with every element, and a benchmark page based on [ReactiveUI's list](https://reactiveui.beatleader.com/reactive/performance).

**Done when:**
- Every line in the appendix is in the gallery or marked as left out.
- The speed targets are met.
- A long play session with menus opening and closing shows no growth in memory.

### 11. Docs, template and beta → `v1.0.0-rc.1`

**Build:** the guide, the API docs, a starter project for `qpm2 templatr`, and two short guides: coming from BSML and coming from ReactiveUI.

**Done when:**
- Someone else gets from an empty folder to their own menu in the headset using only the docs.
- At least two other modders have built or ported a real screen, and the problems they hit are fixed.
- The API is frozen.

### 12. Publish 1.0

- [ ] We've agreed with ReactiveUI's authors on the name, the relationship and a link from their docs. I couldn't find their source or a license in public, so this port must come from the docs and our own code only.
- [ ] Licenses are settled. `bs-cordl-rust`, `scotland2_rs`, `flamingo_rs` and `Quest-BSML` have no license file on GitHub, so their maintainers need to be asked.
- [ ] `reactive_quest_core` and `reactive_quest_macros` 1.0.0 are on crates.io.
- [ ] `reactive_quest` is tagged `v1.0.0`, with a table of which version fits which game version.
- [ ] The gallery `.qmod` is on GitHub Releases and in the [Quest mod index](https://github.com/DanTheMan827/bsqmods). Entries there have an `ai` field (`none`, `assisted` or `fully-vibed`), so it has to say how much AI was used.
- [ ] The docs site is live, and the template builds from a clean machine.
- [ ] The release is announced in the Beat Saber modding community.

**Done when:** a player can install the gallery from the mod index, and a modder can start a project from the template.

After 1.0, each new game version needs new bindings, a run through the gallery and a new tag.

## 7. Risks

| Risk | What we do about it |
|---|---|
| Pointer or frame hooks don't work in the game | **Mitigated (milestone 1 passed).** Both `SendPreWillRenderCanvases` and `EventTrigger.Execute` work in pure Rust, with method-table replacement also proven as a fallback |
| The layout of a C++ callback changes in a future BSML | It would break every C++ mod that uses BSML too, so it's unlikely. The script from section 5.8 would show it |
| A game update changes classes we use | All game code sits behind one trait in one crate, and the gallery shows what broke |
| The Rust bindings move fast (five releases between 19 and 24 December) or stop | Pin exact versions, and update on purpose |
| Too slow on older headsets | **Measured in milestone 1:** 0.053 ms per 1,000 position writes, 0.083 ms per 1,000 color writes, 3.5–5.0 µs idle frame hook; re-measure full screens in milestone 10 |
| `ui!` feels bad in the editor | Autocomplete already works in the stand-in, and milestone 3 keeps a test on it. The builder style always works |
| It feels like a different product from ReactiveUI | Keep its concepts and behavior, and use the appendix as the checklist |

## 8. Decisions

All settled on 27 December 2026.

1. **Syntax:** `ui!`, as shown in section 2.
2. **Pure Rust** as far as possible. C++ is a last resort, and only after we've talked about it.
3. **Input:** hooks first. The fallbacks in section 5.7 are pure Rust too.
4. **Menu button:** in BSML's mod menu, called from Rust.
5. **Game version:** only the newest one until 1.0, because the bindings for each version differ.
6. **Name:** `reactive_quest` stays as a placeholder until milestone 5. It's free on crates.io and `reactive` is taken. There's also an unrelated .NET library called ReactiveUI, so a name of our own may be clearer.
7. **License:** MIT, like Taffy, `quest-hook-rs` and `lapiz_rs`.

## Appendix: ReactiveUI to Rust

| ReactiveUI | Here |
|---|---|
| `class X : ReactiveComponent` with `Construct()` | `#[component] fn X() -> impl View` |
| `Remember(0)` | `signal(0)` |
| `count.Value`, `count.Value = 5` | `count()`, `count.set(5)` |
| `Map`, `Where`, `RememberDerived` | any expression inside `ui!`, or `derived` |
| `AddCallback`, and with `lazy: true` | `effect`, and `on_change` |
| `Text = …` and `sText = …` | one property for both |
| `[StateGen]`, `[Required]` | `#[component]`, positional props |
| `Layout` with `FlexController` | `Row`, `Column` |
| `FlexItem` | `width`, `height`, `grow`, `margin` and so on, on any element |
| Absolute positioning | `pin`, `x`, `y` |
| `ILayoutController` | `LayoutRule` |
| `Enabled` | `visible` |
| `WithinLayoutIfDisabled` | `alpha: 0` |
| `WithPointerEvents(…)` | `on_hover`, `on_press`, `on_release`, `on_drag`, `on_scroll` |
| `GraphicState`, `ColorSet` | `press_state()`, `press.pick(…)` |
| `RememberAnimated(v, 250.ms, curve)` | `animated(v, 250.ms().ease(curve))` |
| `8.fact` | `smooth(8.0)` |
| `AnimationPlayer`, `AnimationTracks` | `timeline()` |
| `Repeater` | `for` |
| `Table`, `ScrollContext`, `Scrollbar` | `List`, `scroll()`, `Scrollbar` |
| `CellContext` | the row's item and `row` |
| `SelectionMode` | the type of the `selected` signal: `Option` or `Vec` |
| `ReactivePool` | handled by `for` and `List`. No public pool in 1.0 |
| `BsTextButton`, `BsPrimaryTextButton`, `BsButton` | `Button`, `PrimaryButton`, `Pressable` |
| `BsToggle`, `BsSlider`, `BsDropdown` | `Toggle`, `Slider`, `Dropdown` |
| `.InNamedRail("Volume")` | `Setting("Volume") { … }` |
| `Modal` with a `Composition` | `Modal(open: signal)` |
| `StartCoroutine` | `spawn(async move { … })` |
| `.Use(parent)` | `mount(parent, …)` |
| Modules, `OnUpdate` | `effect`, `spawn` with `next_frame().await` |
