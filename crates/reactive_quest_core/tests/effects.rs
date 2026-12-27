mod common;
use common::{Log, read};
use reactive_quest_core::{
    Global, Scope, derived, effect, frame, global, live_count, on_cleanup, signal, untracked,
};
use std::panic::panic_any;

#[test]
fn runs_at_once_then_once_per_frame() {
    let (log, price, amount) = (Log::new(), signal(10), signal(1));
    effect(move || log.push(price() * amount()));
    assert_eq!(log.take(), [10]);
    price.set(20);
    amount.set(2);
    amount.set(3);
    assert_eq!(log.take(), []);
    assert_eq!(frame().deliveries, 1);
    assert_eq!(log.take(), [60]);
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn equal_writes_do_nothing() {
    let name = signal("a");
    effect(move || read(name()));
    name.set("a");
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn follows_only_what_the_last_run_read() {
    let (log, first, a, b) = (Log::new(), signal(true), signal(1), signal(10));
    effect(move || log.push(if first() { a() } else { b() }));
    first.set(false);
    frame();
    a.set(2);
    assert_eq!(frame().deliveries, 0);
    b.set(20);
    frame();
    assert_eq!(log.take(), [1, 10, 20]);
}

#[test]
fn peek_and_untracked_do_not_follow() {
    let (a, b, c) = (signal(0), signal(0), signal(0));
    effect(move || read((a(), b.peek(), untracked(|| c.get()))));
    b.set(1);
    c.set(1);
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn text_follows_what_it_shows() {
    let (log, name, count) = (Log::new(), signal("a"), signal(1));
    effect(move || log.push(format!("{name} {count:?}")));
    name.set("b");
    frame();
    count.set(2);
    frame();
    assert_eq!(log.take(), ["a 1", "b 1", "b 2"]);
}

#[test]
fn an_effect_can_write_signals() {
    let (log, celsius, fahrenheit) = (Log::new(), signal(0), signal(32));
    effect(move || log.push(fahrenheit()));
    effect(move || fahrenheit.set(celsius() * 9 / 5 + 32));
    celsius.set(100);
    assert_eq!(frame().rounds, 2);
    assert_eq!(log.take(), [32, 212]);
}

#[test]
fn plus_equals_works_in_effects() {
    let (amount, mut total, mut runs) = (signal(1), signal(0), signal(0));
    effect(move || {
        amount();
        runs += 1
    });
    amount.on_change(move |n| total += n);
    amount.set(5);
    frame();
    assert_eq!((total(), runs()), (5, 2));
}

#[test]
fn an_effect_replaces_what_it_made() {
    let (log, outer, inner) = (Log::new(), signal(0), signal(0));
    effect(move || {
        let o = outer();
        effect(move || log.push((o, inner())));
        untracked(|| effect(move || read(inner())));
    });
    let before = live_count();
    outer.set(1);
    inner.set(1);
    frame();
    assert_eq!(log.take(), [(0, 0), (1, 1)]);
    assert_eq!(live_count(), before);
}

#[test]
fn on_change_skips_the_first_value_and_follows_nothing_else() {
    let (log, amount, other) = (Log::new(), signal(1), signal(0));
    amount.on_change(move |n| log.push((n, other())));
    frame();
    assert_eq!(log.take(), []);
    amount.set(2);
    amount.set(3);
    frame();
    other.set(9);
    assert_eq!(frame().deliveries, 0);
    assert_eq!(log.take(), [(3, 0)]);
}

#[test]
fn a_panic_stays_in_its_effect() {
    let (log, n) = (Log::new(), signal(0));
    effect(move || {
        let n = n();
        assert!(n != 1, "one is not allowed");
        log.push("first")
    });
    effect(move || {
        n();
        log.push("second")
    });
    log.take();
    n.set(1);
    let report = frame();
    assert_eq!(log.take(), ["second"]);
    assert_eq!((report.deliveries, report.panics.len()), (2, 1));
    assert_eq!(report.panics[0].message, "one is not allowed");
    assert!(report.panics[0].made_at.file().ends_with("effects.rs"));
    n.set(2);
    assert!(frame().panics.is_empty());
    assert_eq!(log.take(), ["first", "second"]);
}

#[test]
fn a_frame_inside_a_frame_does_nothing() {
    let (log, n, copy) = (Log::new(), signal(0), signal(0));
    effect(move || {
        copy.set(n());
        log.push(frame().deliveries)
    });
    effect(move || read(copy()));
    n.set(1);
    assert_eq!(frame().deliveries, 2);
    assert_eq!(log.take(), [0, 0]);
}

#[test]
fn a_frame_inside_running_code_waits_for_the_next_one() {
    static FIRST: Global<usize> = global(|| frame().deliveries);
    struct Handle(fn() -> usize);
    impl Drop for Handle {
        fn drop(&mut self) {
            assert_eq!((self.0)(), 0)
        }
    }
    let (log, n) = (Log::new(), signal(0));
    effect(move || log.push(n()));
    let nested = || assert_eq!(frame().deliveries, 0);
    let places: [(&str, &dyn Fn()); 7] = [
        ("effect", &|| effect(nested)),
        ("derived", &|| derived(nested)()),
        ("with", &|| signal(0).with(|_| nested())),
        ("update", &|| signal(0).update(|_| nested())),
        ("cleanup", &|| Scope::new(|| on_cleanup(nested)).0.dispose()),
        ("drop", &|| Scope::new(|| signal(Handle(|| frame().deliveries))).0.dispose()),
        ("global", &|| assert_eq!(FIRST(), 0)),
    ];
    for (place, run) in places {
        n.update(|n| *n += 1);
        run();
        let report = frame();
        assert_eq!((report.deliveries, report.panics.len()), (1, 0), "{place}");
    }
    assert_eq!(log.take(), [0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn an_effect_is_not_started_again_while_it_runs() {
    let (log, n) = (Log::new(), signal(0));
    effect(move || {
        log.push(n());
        if n() == 0 {
            n.set(1);
            frame(); // the game calls it from in here
        }
    });
    assert_eq!(log.take(), [0]);
    assert!(frame().panics.is_empty());
    n.set(2);
    frame();
    assert_eq!(log.take(), [1, 2]);
}

#[test]
fn a_panic_leaves_nothing_running() {
    let (n, other) = (signal(0), signal(0));
    effect(move || {
        if n() == 1 {
            panic_any(5)
        }
    });
    n.set(1);
    assert_eq!(frame().panics[0].message, "a panic without a message");
    other();
    other.set(1);
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn an_effect_does_not_run_when_its_owner_is_about_to_remove_it() {
    let (log, songs, picked) = (Log::new(), signal(vec![10, 20, 30]), signal(Some(2)));
    songs.on_change(move |_| picked.set(None));
    effect(move || {
        if let Some(index) = picked() {
            effect(move || log.push(songs.with(|songs| songs[index])));
        }
    });
    songs.update(|songs| songs.truncate(1));
    let panics = frame().panics;
    assert!(panics.is_empty(), "{panics:?}");
    assert_eq!(log.take(), [30]);
}

#[test]
fn an_effect_does_not_run_when_the_value_that_made_it_is_out_of_date() {
    let (log, songs, picked) = (Log::new(), signal(vec![10, 20, 30]), signal(Some(2)));
    let view = derived(move || {
        if let Some(index) = picked() {
            effect(move || log.push(songs.with(|songs| songs[index])));
        }
    });
    view.peek(); // so that the effect in there is older than the one that reads `view`
    effect(view);
    songs.update(|songs| songs.truncate(1));
    picked.set(None);
    let panics = frame().panics;
    assert!(panics.is_empty(), "{panics:?}");
    assert_eq!(log.take(), [30]);
}

#[test]
fn a_panic_payload_that_panics_on_drop_does_not_crash_frame() {
    struct BadPayload;
    impl Drop for BadPayload {
        fn drop(&mut self) {
            panic!("dropping payload");
        }
    }
    let n = signal(0);
    effect(move || {
        if n() == 1 {
            panic_any(BadPayload);
        }
    });
    n.set(1);
    let report = frame();
    assert_eq!(report.panics.len(), 1);
}
