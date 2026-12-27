mod common;
use common::{Log, read};
use reactive_quest_core::{effect, frame, live_count, signal, untracked};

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
    assert_eq!(report.panics.len(), 1);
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
