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
    fn counts_up() {
        let ui = testing::mount(|| ui! { Counter() });

        assert!(ui.has_text("0"));

        ui.find("+1").click();
        ui.find("+1").click();

        assert!(ui.has_text("2"));
    }
}
