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

#[test]
fn reading_itself_later_on_says_so_too() {
    let (log, n, slot) = (Log::new(), signal(0), Rc::new(Cell::new(None::<Derived<i32>>)));
    let own = slot.clone();
    let value = derived(move || if n() == 1 { own.get().unwrap()() } else { n() });
    slot.set(Some(value));
    effect(move || log.push(value()));
    n.set(1);
    assert!(frame().panics[0].message.contains("reads itself"));
    n.set(2);
    frame();
    assert_eq!(log.take(), [0, 2]);
}

#[test]
fn may_change_a_signal_that_it_read() {
    let (log, page, pages) = (Log::new(), signal(5), signal(3));
    let shown = derived(move || {
        if page() >= pages() {
            page.set(0)
        }
        page()
    });
    effect(move || log.push(shown()));
    page.set(2);
    frame();
    pages.set(1);
    frame();
    assert_eq!(log.take(), [0, 2, 0]);
}

#[test]
fn may_change_a_signal_that_another_one_read() {
    let (log, n, reset) = (Log::new(), signal(5), signal(false));
    let first = derived(move || n() * 10);
    let second = derived(move || {
        if reset() {
            n.set(0)
        }
    });
    effect(move || log.push((first(), second()).0));
    reset.set(true);
    frame();
    reset.set(false);
    n.set(2);
    frame();
    assert_eq!(log.take(), [50, 0, 20]);
}

#[test]
fn an_old_value_that_panics_when_it_drops_stops_nobody() {
    #[derive(Clone, PartialEq)]
    struct Bad(i32);
    impl Drop for Bad {
        fn drop(&mut self) {
            assert!(self.0 != 1, "one")
        }
    }
    let (log, n) = (Log::new(), signal(1));
    let bad = derived(move || Bad(n()));
    effect(move || log.push(bad.with(|b| b.0)));
    n.set(2);
    assert_eq!(frame().panics[0].message, "one");
    n.set(3);
    frame();
    assert_eq!(log.take(), [1, 2, 3]);
}

#[test]
fn values_that_read_each_other_say_so() {
    let (log, n, slot) = (Log::new(), signal(0), Rc::new(Cell::new(None::<Derived<i32>>)));
    let other = slot.clone();
    let looping = derived(move || n() > 0);
    let first = derived(move || if looping() { other.get().unwrap()() } else { n() });
    let second = derived(first);
    slot.set(Some(second));
    effect(move || log.push(second()));
    n.set(1);
    let report = frame();
    n.set(2);
    frame();
    assert!(report.panics[0].message.contains("reads itself"), "{report:?}");
    n.set(-1);
    frame();
    assert_eq!(log.take(), [0, -1]);
}

#[test]
fn a_value_that_changes_what_it_read_and_then_reads_itself_says_so() {
    let (n, slot) = (signal(0), Rc::new(Cell::new(None::<Derived<i32>>)));
    let own = slot.clone();
    let value = derived(move || {
        n.set(n() + 1);
        own.get().unwrap()()
    });
    slot.set(Some(value));
    assert!(panic_message(|| read(value())).contains("reads itself"));
}

#[test]
fn a_loop_through_a_value_that_was_read_before_says_so() {
    let (n, slot) = (signal(0), Rc::new(Cell::new(None::<Derived<i32>>)));
    let other = slot.clone();
    let first = derived(move || if n() > 0 { other.get().unwrap()() + 1 } else { 0 });
    let second = derived(move || first() + 1);
    slot.set(Some(second));
    read(second());
    effect(move || read(first()));
    n.set(1);
    let report = frame();
    assert!(!report.cut_off, "{report:?}");
    assert!(report.panics[0].message.contains("reads itself"), "{report:?}");
}

#[test]
fn a_loop_that_is_over_is_forgotten() {
    let (looping, slot) = (signal(true), Rc::new(Cell::new(None::<Derived<i32>>)));
    let other = slot.clone();
    let first = derived(move || if looping() { other.get().unwrap()() } else { 1 });
    let second = derived(move || first() + 1);
    slot.set(Some(second));
    assert!(panic_message(|| read(first())).contains("reads itself"));
    looping.set(false);
    assert_eq!((first(), second()), (1, 2));
}

#[test]
fn report_names_the_derived_value_that_panicked() {
    let n = signal(1);
    let (inverse, line) = (derived(move || 10 / n()), line!());
    effect(move || read(inverse()));
    n.set(0);
    let report = frame();
    assert_eq!(report.panics.len(), 1);
    assert_eq!(report.panics[0].made_at.line(), line);
}

#[test]
fn long_evaluated_chain_refreshes_without_stack_overflow() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let root = signal(0);
            let mut cur = derived(move || root() + 1);
            read(cur());
            for _ in 1..2000 {
                let prev = cur;
                cur = derived(move || prev() + 1);
                read(cur());
            }
            assert_eq!(cur(), 2000);
            root.set(5);
            assert_eq!(cur(), 2005);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn deep_uninitialized_chain_panics_instead_of_overflowing_the_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let root = signal(0);
            let mut cur = derived(move || root() + 1);
            for _ in 1..2000 {
                let prev = cur;
                cur = derived(move || prev() + 1);
            }
            let msg = panic_message(|| read(cur()));
            assert!(msg.contains("nested more than"), "{msg}");
        })
        .unwrap()
        .join()
        .unwrap();
}
