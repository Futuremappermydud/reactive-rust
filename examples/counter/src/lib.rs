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
            PrimaryButton("+1", on_click: || count += 1)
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

    Screen::new("Counter", || ui! { Counter() }).add_to_mod_menu("Count things, in VR");
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive_quest::testing;

    #[test]
    fn counts_up() {
        let ui = testing::mount(|| ui! { Counter() });

        assert!(ui.has_text("0"));

        ui.find("+1").click();
        ui.find("+1").click();

        assert!(ui.has_text("2"));
    }
}
