//! The Counter example from sections 2.1, 2.13, and 2.14 of the design spec.
//!
//! Runs as a Beat Saber Quest mod on `aarch64-linux-android` and as a desktop unit test via
//! `cargo test -p counter` from the exact same component definition.

use reactive_quest::prelude::*;

#[component]
pub fn Counter() -> impl View {
    let count = signal(0);

    ui! {
        Column(gap: 2, align: Center, justify: Center) {
            Label("{count}", font_size: 9)
            PrimaryButton("+1", min_width: 22, radius: 3, tooltip: "Add one", on_click: || count += 1)
        }
    }
}

/// A second menu entry demonstrating two-way settings bindings.
#[component]
pub fn Settings() -> impl View {
    let enabled = signal(true);
    let volume = signal(70.0);
    let language = signal("English");

    ui! {
        Column(align: Center, justify: Center) {
            Panel(gap: 2, width: 86, padding: 4, radius: 4, color: INK) {
                Setting("Sound") { Toggle(enabled, tooltip: "Enable sound in this example") }
                Setting("Volume") { Slider(volume, width: 42, range: 0.0..=100.0, step: 5) }
                Setting("Language") { Dropdown(language, options: ["English", "French", "Spanish"]) }
                if enabled() {
                    Label("Volume is at {volume:.0}%", color: SKY)
                } else {
                    Label("Muted", color: GRAY)
                }
            }
        }
    }
}

/// A third menu entry with the other controls: text, scrolling, a color, a dialog and a spinner.
#[component]
pub fn Controls() -> impl View {
    let search = signal(String::new());
    let color = signal(SKY);
    let asking = signal(false);
    let removed = signal(0);
    let position = scroll();
    let matching = move || {
        let wanted = search().to_lowercase();
        (1..=30)
            .map(|i| format!("Song {i}"))
            .filter(|song| song.to_lowercase().contains(&wanted))
            .collect::<Vec<_>>()
    };

    ui! {
        Column(align: Center, justify: Center) {
            Panel(gap: 2, width: 96, height: 66, padding: 4, radius: 4, color: INK) {
                Row(gap: 2, align: Center) {
                    TextField(search, placeholder: "Search", max_length: 20, grow: 1)
                    ColorPicker(color, tooltip: "Color of the songs")
                    Spinner(size: 6, color: color)
                }
                Row(gap: 1, grow: 1, shrink: 1) {
                    ScrollArea(scroll: position, gap: 1, grow: 1) {
                        for song in matching() {
                            Label("{song}", height: 6, color: color)
                        }
                    }
                    Scrollbar(position)
                }
                Row(gap: 2, align: Center, justify: SpaceBetween) {
                    Label("Removed {removed} times")
                    Button("Remove", on_click: || asking.set(true))
                }
                Modal(open: asking, padding: 4, gap: 3, align: Center) {
                    Label("Pretend to remove a song?")
                    Row(gap: 2) {
                        Button("Keep it", on_click: || asking.set(false))
                        PrimaryButton("Yes", on_click: || { removed += 1; asking.set(false) })
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "C" fn setup(info: &mut scotland2_rs::scotland2_raw::CModInfo) {
    *info = scotland2_rs::ModInfo {
        id: "reactive_counter".into(),
        version: "0.1.0".into(),
        version_long: 1,
    }
    .into();
    reactive_quest::setup_log("reactive_counter");
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "C" fn late_load() {
    reactive_quest::init();

    Screen::new("Example controls", || ui! { Controls() })
        .add_to_mod_menu("Try text, scrolling, colors and dialogs");
    Screen::new("Example settings", || ui! { Settings() })
        .add_to_mod_menu("Try the settings controls");
    Screen::new("Counter", || ui! { Counter() }).add_to_mod_menu("Count things, in VR");
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive_quest::testing;

    #[test]
    fn settings_are_live() {
        let ui = testing::mount_in(Size::new(160.0, 80.0), || ui! { Settings() });
        ui.find("+").click();
        assert!(ui.has_text("Volume is at 75%"));
        ui.find("On").click();
        assert!(ui.has_text("Muted"));
        ui.find("English").click();
        ui.find("Spanish").click();
        assert!(!ui.has_text("English"));
        assert!(ui.has_text("Spanish"));
    }

    #[test]
    fn controls_work_together() {
        let ui = testing::mount_in(Size::new(160.0, 80.0), || ui! { Controls() });
        ui.find("Search").click();
        for key in ["s", "o", "n", "g", "Space", "3"] {
            ui.find(key).click();
        }
        ui.find("Done").click();
        assert!(ui.has_text("Song 3") && ui.has_text("Song 30") && !ui.has_text("Song 4"));
        ui.find("Remove").click();
        ui.find("Yes").click();
        assert!(ui.has_text("Removed 1 times"));
        assert!(!ui.has_text("Yes"));
    }

    #[test]
    fn counts_up() {
        let ui = testing::mount(|| ui! { Counter() });

        assert!(ui.has_text("0"));

        ui.find("+1").click();
        ui.find("+1").click();

        assert!(ui.has_text("2"));
    }
}
