mod common;
use common::{Log, panic_message, read};
use reactive_quest_core::{Derived, derived, effect, frame, signal};
use std::{cell::Cell, rc::Rc};

#[test]
fn runs_when_read_and_only_after_a_change() {
    let (log, n) = (Log::new(), signal(1));
    let double = derived(move || {
        log.push(n());
        n() * 2
    });
    assert_eq!(log.take(), []);
    assert_eq!((double(), double()), (2, 2));
    assert_eq!(log.take(), [1]);
    n.set(5);
    assert_eq!(double(), 10);
}

#[test]
fn a_diamond_updates_once() {
    let (log, n) = (Log::new(), signal(1));
    let (left, right) = (derived(move || n() + 1), derived(move || n() * 10));
    effect(move || log.push((left(), right())));
    n.set(2);
    assert_eq!(frame().deliveries, 1);
    assert_eq!(log.take(), [(2, 10), (3, 20)]);
}

#[test]
fn passes_on_only_different_results() {
    let (log, n) = (Log::new(), signal(1));
    let even = derived(move || n() % 2 == 0);
    let word = derived(move || if even() { "even" } else { "odd" });
    effect(move || log.push(word()));
    n.set(3);
    assert_eq!(frame().deliveries, 0);
    n.set(4);
    frame();
    assert_eq!(log.take(), ["odd", "even"]);
}

#[test]
fn checks_its_inputs_in_the_order_it_read_them() {
    let (log, list) = (Log::new(), signal(vec![7]));
    let any = derived(move || list.with(|l| !l.is_empty()));
    let first = derived(move || {
        log.push("first");
        list.with(|l| l[0])
    });
    effect(move || {
        if any() {
            read(first())
        }
    });
    assert_eq!(log.take(), ["first"]);
    list.update(|l| l.clear());
    frame();
    assert!(log.take().is_empty());
}

#[test]
fn an_input_can_change_while_it_is_being_read() {
    let n = signal(1);
    let double = derived(move || n() * 2);
    let (old, new) = double.with(|old| {
        n.set(5);
        (*old, double())
    });
    assert_eq!((old, new), (2, 10));
}

#[test]
fn a_panic_lasts_until_an_input_changes() {
    let (log, n) = (Log::new(), signal(1));
    let inverse = derived(move || 10 / n());
    effect(move || log.push(inverse()));
    for look_first in [true, false] {
        n.set(0);
        if look_first {
            assert!(panic_message(|| read(inverse())).contains("divide by zero"));
        }
        assert!(frame().panics[0].message.contains("divide by zero"));
        n.set(5);
        assert!(frame().panics.is_empty());
    }
    assert_eq!(log.take(), [10, 2, 2]);
}

#[test]
fn text_follows_what_it_shows() {
    let (log, n) = (Log::new(), signal(1));
    let double = derived(move || n() * 2);
    effect(move || log.push(format!("{double} {double:?}")));
    n.set(2);
    frame();
    assert_eq!(log.take(), ["2 2", "4 4"]);
}

#[test]
fn peek_does_not_follow_and_on_change_skips_the_first_value() {
    let (log, n) = (Log::new(), signal(1));
    let double = derived(move || n() * 2);
    effect(move || read(double.peek()));
    double.on_change(move |d| log.push(d));
    assert_eq!(log.take(), []);
    n.set(2);
    assert_eq!(frame().deliveries, 1);
    assert_eq!(log.take(), [4]);
}

#[test]
fn a_value_that_reads_itself_says_so() {
    let slot = Rc::new(Cell::new(None::<Derived<i32>>));
    let own = slot.clone();
    let endless = derived(move || own.get().unwrap()() + 1);
    slot.set(Some(endless));
    let message = panic_message(|| read(endless()));
    assert!(message.contains("derived.rs:") && message.contains("reads itself"), "{message}");
}

#[test]
fn the_same_panic_again_is_no_change() {
    let (n, other) = (signal(1), signal(0));
    let inverse = derived(move || {
        other();
        10 / n()
    });
    effect(move || read(inverse()));
    n.set(0);
    assert_eq!(frame().panics.len(), 1);
    other.set(1);
    assert_eq!(frame().deliveries, 0);
}
