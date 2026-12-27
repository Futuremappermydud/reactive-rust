mod common;
use common::{Log, panic_message, read};
use reactive_quest_core::{Global, Scope, Signal, effect, frame, global, live_count, signal};

static SPEED: Global<f32> = global(|| 1.0);
static VOLUME: Global<f32> = global(|| 1.0);

#[test]
fn each_static_is_one_value() {
    assert_eq!((SPEED(), VOLUME()), (1.0, 1.0));
    SPEED.set(1.5);
    assert_eq!((SPEED(), VOLUME()), (1.5, 1.0));
    assert_eq!(format!("{SPEED:.2}"), "1.50");
}

#[test]
fn outlives_the_scope_that_used_it_first() {
    let (scope, _) = Scope::new(|| SPEED.set(2.0));
    scope.dispose();
    assert_eq!(SPEED(), 2.0);
}

#[test]
fn updates_its_readers() {
    let log = Log::new();
    effect(move || log.push(SPEED()));
    SPEED.on_change(move |s| log.push(s * 10.0));
    SPEED.update(|s| *s += 1.0);
    frame();
    assert_eq!(log.take(), [1.0, 2.0, 20.0]);
}

#[test]
fn reports_name_the_line_of_the_static() {
    static BROKEN: (Global<i32>, u32) = (global(|| 0), line!());
    BROKEN.0.remote().update(|_| panic!("no"));
    assert_eq!(frame().panics[0].made_at.line(), BROKEN.1);
    effect(|| BROKEN.0.set(BROKEN.0() + 1));
    assert_eq!(frame().unsettled[0].line(), BROKEN.1);
}

#[test]
fn every_way_to_read_it_follows_it_except_peek() {
    let log = Log::new();
    effect(move || log.push(("get", SPEED.get())));
    effect(move || log.push(("with", SPEED.with(|s| *s))));
    effect(move || log.push(("signal", SPEED.signal()())));
    effect(move || log.push(("text", format!("{SPEED}").parse().unwrap())));
    effect(move || log.push(("peek", SPEED.peek())));
    log.take();
    SPEED.set(2.0);
    frame();
    assert_eq!(log.take(), [("get", 2.0), ("with", 2.0), ("signal", 2.0), ("text", 2.0)]);
}

#[test]
fn its_first_value_follows_nothing() {
    static DOUBLE: Global<f32> = global(|| SPEED() * 2.0);
    let log = Log::new();
    effect(move || log.push(DOUBLE()));
    SPEED.set(3.0);
    assert_eq!(frame().deliveries, 0);
    assert_eq!(log.take(), [2.0]);
}

#[test]
fn signals_inside_it_outlive_the_scope_too() {
    static INNER: Global<Signal<i32>> = global(|| signal(5));
    let (scope, _) = Scope::new(|| INNER.signal());
    scope.dispose();
    assert_eq!(INNER()(), 5);
}

#[test]
fn globals_that_need_each_other_first_say_so() {
    static A: Global<i32> = global(|| B() + 1);
    static B: Global<i32> = global(|| A() + 1);
    assert!(panic_message(|| read(A())).contains("reads itself"));
}

#[test]
#[allow(clippy::declare_interior_mutable_const, clippy::borrow_interior_mutable_const)]
fn a_const_global_panics_and_leaves_nothing_behind() {
    const BAD: Global<i32> = global(|| 1);
    let before = live_count();
    let msg = panic_message(|| read(BAD()));
    assert!(msg.contains("const") && msg.contains("static"), "{msg}");
    assert_eq!(live_count(), before);
}
