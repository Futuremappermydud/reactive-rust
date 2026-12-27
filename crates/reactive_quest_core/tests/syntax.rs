//! End-to-end tests of `ui!`, `#[component]`, builder style, control flow, and debug warnings
//! covering the section 2 samples of the design doc.

use reactive_quest_core::{live_count, prelude::*, take_warnings, testing};
use std::{cell::RefCell, rc::Rc};

// --- Section 2.1 + 2.14: Counter ---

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

#[test]
fn counts_up() {
    let before = live_count();
    let ui = testing::mount(|| ui! { Counter() });

    assert!(ui.has_text("0"));
    assert_eq!(ui.find("0").data().font_size, 9.0);

    ui.find("+1").click();
    ui.find("+1").click();

    assert!(ui.has_text("2"));
    ui.unmount();
    assert_eq!(live_count(), before);
}

// --- Section 2.5: StatBar and Card ---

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
        Column {
            StatBar("Accuracy", accuracy)
            StatBar("Energy", 62, color: RED)
            StatBar("Combo", combo() as f32, max: 500, grow: 1)
        }
    }
}

#[test]
fn stat_bars_update_reactively() {
    let accuracy = signal(95.0);
    let combo = signal(120u32);
    let ui = testing::mount(move || stats(accuracy, combo));

    assert!(ui.has_text("Accuracy"));
    assert!(ui.has_text("95 / 100"));
    assert!(ui.has_text("Energy"));
    assert!(ui.has_text("62 / 100"));
    assert!(ui.has_text("Combo"));
    assert!(ui.has_text("120 / 500"));

    accuracy.set(98.4);
    combo.set(250);
    ui.frame();

    assert!(ui.has_text("98 / 100"));
    assert!(ui.has_text("250 / 500"));
}

#[component]
fn Card(title: Text, children: Children) -> impl View {
    ui! {
        Panel(color: INK, radius: 2, padding: 3, gap: 2) {
            Label(title, font_size: 5, style: Bold)
            children
        }
    }
}

#[test]
fn card_wraps_children_and_updates_title() {
    let song = signal(String::from("Escape"));
    let skipped = signal(0);
    let ui = testing::mount(move || {
        ui! {
            Card("Now playing") {
                Label("{song}")
                Button("Skip", on_click: || skipped += 1)
            }
        }
    });

    assert!(ui.has_text("Now playing"));
    assert_eq!(ui.find("Now playing").data().font_style, Bold);
    assert!(ui.has_text("Escape"));

    song.set(String::from("Breezer"));
    ui.frame();
    assert!(ui.has_text("Breezer"));

    ui.find("Skip").click();
    assert_eq!(skipped(), 1);
}

// --- Section 2.6: SongRow & Results (`if`, `else if`, `for`, `if let`) ---

#[derive(Clone, PartialEq, Debug)]
struct Song {
    title: String,
    cover: ImageSource,
}

impl Song {
    fn new(title: &str) -> Self {
        Song { title: title.to_string(), cover: ImageSource::Named(format!("{title}.png")) }
    }
}

#[component]
fn SongRow(
    song: Song,
    #[default] on_pick: Callback<Song>,
    #[default] on_play: Callback<Song>,
) -> impl View {
    ui! {
        Row(gap: 2, align: Center, on_click: || on_pick(song)) {
            Image(song.cover, width: 6, height: 6)
            Label("{song.title}")
            Button("Play", on_click: || on_play(song))
        }
    }
}

#[component]
fn Results(
    songs: Signal<Vec<Song>>,
    loading: Signal<bool>,
    played: Rc<RefCell<Vec<String>>>,
) -> impl View {
    let picked = signal(None::<Song>);

    ui! {
        Column(gap: 2) {
            if loading() {
                Label("Loading...")
            } else if songs().is_empty() {
                "No songs match your search."
            } else {
                for song in songs() {
                    SongRow(
                        song,
                        on_pick: |song| picked.set(Some(song)),
                        on_play: |song| played.borrow_mut().push(song.title),
                    )
                }
            }

            if let Some(song) = picked() {
                Label("Picked: {song.title}")
                Button("Clear", on_click: || picked.set(None))
            }
        }
    }
}

#[test]
fn results_control_flow_and_for_reuse() {
    let songs = signal(vec![Song::new("Alpha"), Song::new("Beta"), Song::new("Gamma")]);
    let loading = signal(true);
    let played = Rc::new(RefCell::new(Vec::new()));
    let played_ref = played.clone();

    let ui = testing::mount(move || ui! { Results(songs, loading, played_ref) });
    assert_eq!(ui.texts(), ["Loading..."]);

    // Changing songs while loading does not rebuild the `if` branch.
    let creates_while_loading = ui.creates();
    songs.set(vec![]);
    ui.frame();
    assert_eq!(ui.creates(), creates_while_loading);
    assert_eq!(ui.texts(), ["Loading..."]);

    // Switching to empty branch.
    loading.set(false);
    ui.frame();
    assert_eq!(ui.texts(), ["No songs match your search."]);

    // Switching to populated list.
    songs.set(vec![Song::new("Alpha"), Song::new("Beta"), Song::new("Gamma")]);
    ui.frame();
    assert_eq!(ui.texts(), ["Alpha", "Play", "Beta", "Play", "Gamma", "Play"]);

    // Clicking a row bubbles from Label to Row's `on_click` and updates `if let Some(song)`.
    ui.find("Beta").click();
    assert!(ui.has_text("Picked: Beta"));

    // Clicking Play fires `on_play` for that song.
    ui.find_all("Play")[2].click();
    assert_eq!(*played.borrow(), ["Gamma"]);

    // Clicking Clear removes the `if let` section.
    ui.find("Clear").click();
    assert!(!ui.has_text("Picked: Beta"));

    // Reordering rows moves them without recreating any backend nodes!
    let creates_before_reorder = ui.creates();
    songs.set(vec![Song::new("Gamma"), Song::new("Alpha"), Song::new("Beta")]);
    ui.frame();
    assert_eq!(ui.creates(), creates_before_reorder, "reordered rows must be moved, not rebuilt");
    assert!(ui.moves() > 0);
    assert_eq!(ui.texts(), ["Gamma", "Play", "Alpha", "Play", "Beta", "Play"]);
}

// --- Section 2.11-style `match` in `ui!` ---

#[derive(Clone, PartialEq)]
enum LoadState {
    Pending,
    Ready(Vec<String>),
    Failed(String),
}

#[test]
fn match_updates_when_value_changes() {
    let state = signal(LoadState::Pending);
    let ui = testing::mount(move || {
        ui! {
            match state() {
                LoadState::Pending => Label("Pending")
                LoadState::Ready(items) => Column(gap: 1) {
                    for item in items {
                        Label("{item}")
                    }
                }
                LoadState::Failed(why) => Label("Failed: {why}", color: RED)
            }
        }
    });

    assert_eq!(ui.texts(), ["Pending"]);
    state.set(LoadState::Ready(vec!["First".into(), "Second".into()]));
    ui.frame();
    assert_eq!(ui.texts(), ["First", "Second"]);
    state.set(LoadState::Failed("offline".into()));
    ui.frame();
    assert_eq!(ui.texts(), ["Failed: offline"]);
    assert_eq!(ui.find("Failed: offline").data().color, Some(RED));
}

// --- Section 2.15: Builder style without the macro ---

#[test]
fn builder_style_without_macro() {
    let mut count = signal(0);
    let ui = testing::mount(move || {
        Column::new().gap(2).align(Center).children(views![
            Label::new(move || format!("{count}")).font_size(9),
            PrimaryButton::new("+1").on_click(move || count += 1),
        ])
    });

    assert!(ui.has_text("0"));
    ui.find("+1").click();
    assert!(ui.has_text("1"));
}

// --- Section 2.4 + 2.6: Global format string, visible & alpha ---

static SPEED: Global<f32> = global(|| 1.0);

#[test]
fn global_format_string_and_visibility() {
    let shown = signal(true);
    let fade = signal(1.0f32);
    let ui = testing::mount(move || {
        ui! {
            Column {
                Label("Speed: {SPEED:.1}x", visible: shown, alpha: fade)
                Label("{{literal}} {SPEED:.0}")
            }
        }
    });

    assert!(ui.has_text("Speed: 1.0x"));
    assert!(ui.has_text("{literal} 1"));

    SPEED.set(1.5);
    fade.set(0.0);
    ui.frame();
    assert!(ui.has_text("Speed: 1.5x"));
    assert_eq!(ui.find("Speed: 1.5x").data().alpha, 0.0);

    shown.set(false);
    ui.frame();
    assert!(!ui.has_text("Speed: 1.5x"));
}

// --- Section 2.17: Debug warning on signal read in component body ---

#[component]
fn LikeLabel(liked: Signal<bool>) -> impl View {
    let stale = if liked() { "Liked" } else { "Like" }; // triggers debug warning
    let peeked = if liked.peek() { "P-Liked" } else { "P-Like" }; // silent
    let fresh = derived(move || if liked() { "F-Liked" } else { "F-Like" }); // silent

    ui! {
        Column {
            Label(stale)
            Label(peeked)
            Label(fresh)
        }
    }
}

#[test]
fn reading_signal_in_component_body_warns_in_debug() {
    let _ = take_warnings();
    let liked = signal(false);
    let ui = testing::mount(move || ui! { LikeLabel(liked) });

    let warnings = take_warnings();
    if cfg!(debug_assertions) {
        assert_eq!(warnings.len(), 1, "expected exactly 1 warning, got {warnings:?}");
        assert_eq!(warnings[0].component, "LikeLabel");
        assert!(warnings[0].message.contains("peek()"), "{}", warnings[0].message);
    }

    liked.set(true);
    ui.frame();
    assert!(ui.has_text("Like")); // stale stayed "Like"
    assert!(ui.has_text("F-Liked")); // fresh updated
    assert!(take_warnings().is_empty());
}
