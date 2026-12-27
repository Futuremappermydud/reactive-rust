//! `claim_thread` is for the whole process, so this file has only one test.
mod common;
use common::{panic_message, read};
use reactive_quest_core::{Global, claim_thread, frame, global};
use std::thread::spawn;

static SPEED: Global<f32> = global(|| 1.0);

#[test]
fn other_threads_are_told_to_use_remote() {
    claim_thread();
    claim_thread(); // the same thread again is fine
    let remote = SPEED.remote();
    let message = spawn(|| panic_message(|| read(SPEED()))).join().unwrap();
    assert!(message.contains(".remote()"), "{message}");
    let message = spawn(|| panic_message(claim_thread)).join().unwrap();
    assert!(message.contains("another thread"), "{message}");
    spawn(move || remote.set(2.0)).join().unwrap();
    frame();
    assert_eq!(SPEED(), 2.0);
}
