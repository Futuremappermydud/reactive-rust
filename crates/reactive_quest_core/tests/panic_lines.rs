//! A panic has to point at the mod's own line, or the log is no help. The panic hook is for the
//! whole process, so this file has only one test.
mod common;
use common::{panic_message, read};
use reactive_quest_core::{
    Global, Scope, claim_thread, derived, effect, global, on_cleanup, signal,
};
use std::{
    panic::{set_hook, take_hook},
    sync::Mutex,
    thread::spawn,
};

static SPEED: Global<i32> = global(|| 1);
static LINE: Mutex<String> = Mutex::new(String::new());

#[test]
fn panics_point_at_the_line_that_caused_them() {
    let mut lines = vec![];
    let main = std::thread::current().id();
    set_hook(Box::new(move |info| {
        // A panic hook that touches signals on the main thread must not double-panic on a held
        // table borrow.
        if std::thread::current().id() == main {
            let _ = SPEED.peek();
        }
        *LINE.lock().unwrap() = info.location().unwrap().to_string();
    }));
    let (scope, (count, on, double, inner)) =
        Scope::new(|| (signal(1), signal(true), derived(|| 2), Scope::new(|| ()).0));
    scope.dispose();
    let cases: &[(&str, &dyn Fn())] = &[
        ("signal.get", &|| read(count.get())),
        ("signal.peek", &|| read(count.peek())),
        ("signal.with", &|| count.with(|_| ())),
        ("signal.set", &|| count.set(2)),
        ("signal.update", &|| count.update(|_| ())),
        ("signal.toggle", &|| on.toggle()),
        ("signal += 1", &|| {
            let mut count = count;
            count += 1
        }),
        ("derived.get", &|| read(double.get())),
        ("derived.peek", &|| read(double.peek())),
        ("derived.with", &|| double.with(|_| ())),
        ("signal", &|| inner.run(|| read(signal(1)))),
        ("derived", &|| inner.run(|| read(derived(|| 1)))),
        ("effect", &|| inner.run(|| effect(|| ()))),
        ("on_change", &|| inner.run(|| SPEED.on_change(|_| ()))),
        ("Scope::new", &|| inner.run(|| read(Scope::new(|| ())))),
        ("on_cleanup", &|| inner.run(|| on_cleanup(|| ()))),
    ];
    for &(name, run) in cases {
        panic_message(run);
        lines.push((name, LINE.lock().unwrap().clone()));
    }
    claim_thread();
    let cases: [(&str, fn()); 9] = [
        ("global.get", || read(SPEED.get())),
        ("global.peek", || read(SPEED.peek())),
        ("global.with", || SPEED.with(|_| ())),
        ("global.set", || SPEED.set(2)),
        ("global.update", || SPEED.update(|_| ())),
        ("global.on_change", || SPEED.on_change(|_| ())),
        ("global.remote", || read(SPEED.remote())),
        ("global.signal", || read(SPEED.signal())),
        ("claim_thread", || {
            claim_thread();
        }),
    ];
    for (name, run) in cases {
        spawn(move || panic_message(run)).join().unwrap();
        lines.push((name, LINE.lock().unwrap().clone()));
    }
    drop(take_hook());
    lines.retain(|(_, line)| !line.contains("panic_lines.rs"));
    assert!(lines.is_empty(), "these point somewhere else: {lines:#?}");
}
