mod common;
use common::{Log, read};
use reactive_quest_core::{derived, effect, frame, signal};

#[test]
fn an_endless_loop_stops_after_100_rounds() {
    let (log, n, quiet) = (Log::new(), signal(0), signal(0));
    let (a, b, line) = (signal(0), signal(0), line!());
    effect(move || b.set(a() + 1));
    effect(move || a.set(b() + 1));
    effect(move || {
        quiet.set(n());
        log.push(n())
    });
    n.set(1);
    let report = frame();
    assert!(report.cut_off);
    assert_eq!(report.rounds, 100);
    assert_eq!(report.unsettled.iter().map(|at| at.line()).collect::<Vec<_>>(), [line, line]);
    assert_eq!(log.take(), [0, 1]);
    assert!(frame().cut_off);
}

#[test]
fn a_frame_makes_at_most_100_000_deliveries() {
    let n = signal(0);
    for _ in 0..100_001 {
        effect(move || read(n()));
    }
    n.set(1);
    let report = frame();
    assert_eq!((report.deliveries, report.cut_off), (100_000, true));
    let report = frame();
    assert_eq!((report.deliveries, report.cut_off), (1, false));
}

#[test]
fn a_report_names_only_signals_that_changed_in_its_own_frame() {
    let (on, first) = (signal(true), signal(0));
    effect(move || {
        if on() {
            first.set(first() + 1)
        }
    });
    assert!(frame().cut_off);
    on.set(false);
    let (second, line) = (signal(0), line!());
    let next = derived(move || second() + 1);
    effect(move || second.set(next()));
    let unsettled = frame().unsettled;
    assert_eq!(unsettled.iter().map(|at| at.line()).collect::<Vec<_>>(), [line]);
}
