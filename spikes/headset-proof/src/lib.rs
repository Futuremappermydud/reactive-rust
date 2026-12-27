#![feature(raw_dylib_elf)]
#![allow(incomplete_features)]

mod bsml;
mod frames;
mod input;
mod measure;
mod view;

use quest_hook::HookInstallError;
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
        view::install();
        input::install();
        bsml::menu_button("Proof: open", "Opens the test view", view::open);
        bsml::menu_button(
            "Proof: 20 rounds",
            "Opens and closes it 20 times",
            view::start_rounds,
        );
        bsml::menu_button("Proof: measure", "Writes timings to the log", measure::run);
        bsml::menu_button("Proof: restart", "Restarts the menu", view::restart_game);
        bsml::menu_button("Proof: panic", "The game has to survive this", || {
            panic!("on purpose")
        });
        info!("loaded");
        Ok(())
    });
}

/// Runs our own code inside a hook or callback. Logs panics and game errors instead of letting them
/// out.
pub fn guard(what: &str, f: impl FnOnce() -> Game) {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => error!("{what}: game error: {e:?}"),
        Err(_) => error!("{what}: panicked"),
    }
}

/// Logs how it went. A hook that fails is a result here, not a reason to stop.
pub fn installed<T>(hook: &str, result: Result<T, HookInstallError>) {
    match result {
        Ok(_) => info!("hook {hook}: installed"),
        Err(e) => error!("hook {hook}: {e}"),
    }
}
