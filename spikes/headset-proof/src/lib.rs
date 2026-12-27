mod frames;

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
