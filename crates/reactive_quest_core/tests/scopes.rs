mod common;
use common::{Log, panic_message, read};
use reactive_quest_core::{
    Derived, Scope, Signal, derived, effect, frame, live_count, on_cleanup, signal,
};
use std::{cell::Cell, rc::Rc};

#[test]
fn nothing_is_left_behind() {
    let (outside, value) = (signal(0), Rc::new(()));
    let before = live_count();
    let (scope, _) = Scope::new(|| {
        let inside = signal(value.clone());
        let sum = derived(move || outside() + 1);
        effect(move || read((sum(), inside.with(|_| ()))));
        outside.on_change(|_| ());
    });
    assert_eq!(Rc::strong_count(&value), 2);
    scope.dispose();
    assert_eq!((live_count(), Rc::strong_count(&value)), (before, 1));
    outside.set(1);
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn cleans_up_children_first_and_newest_first() {
    let log = Log::new();
    let (scope, _) = Scope::new(|| {
        on_cleanup(move || log.push("first"));
        on_cleanup(move || log.push("second"));
        Scope::new(|| on_cleanup(move || log.push("child")));
    });
    scope.dispose();
    assert_eq!(log.take(), ["child", "second", "first"]);
}

#[test]
fn things_made_later_belong_to_the_scope_they_were_made_in() {
    let before = live_count();
    let (scope, _) = Scope::new(|| ());
    scope.run(|| read(signal(1)));
    scope.dispose();
    assert_eq!(live_count(), before);
}

#[test]
fn a_removed_effect_never_runs() {
    let (log, n, slot) = (Log::new(), signal(0), Rc::new(Cell::new(None::<Scope>)));
    let taken = slot.clone();
    effect(move || {
        if n() == 1 {
            taken.take().unwrap().dispose()
        }
    });
    slot.set(Some(Scope::new(|| effect(move || log.push(n()))).0));
    n.set(1);
    frame();
    assert_eq!(log.take(), [0]);
}

#[test]
fn an_effect_can_remove_its_own_scope() {
    let (log, n, slot) = (Log::new(), signal(0), Rc::new(Cell::new(None::<Scope>)));
    let own = slot.clone();
    let (scope, _) = Scope::new(|| {
        effect(move || {
            if n() == 1 {
                own.take().unwrap().dispose();
                read(n()); // still works, but there's nothing left to follow it
                log.push("closed")
            }
        })
    });
    slot.set(Some(scope));
    n.set(1);
    assert!(frame().panics.is_empty());
    n.set(2);
    assert_eq!(frame().deliveries, 0);
    assert_eq!(log.take(), ["closed"]);
}

#[test]
fn values_may_use_signals_when_their_scope_or_thread_ends() {
    struct Handle(Signal<i32>);
    impl Drop for Handle {
        fn drop(&mut self) {
            self.0.update(|n| *n += 1)
        }
    }
    let closed = signal(0);
    Scope::new(|| signal(Handle(closed))).0.dispose();
    assert_eq!(closed(), 1);
    std::thread::spawn(|| read(signal(Handle(signal(0))))).join().unwrap();
}

#[test]
fn a_bad_cleanup_does_not_stop_the_others() {
    struct Bad;
    impl Drop for Bad {
        fn drop(&mut self) {
            panic!("value")
        }
    }
    let (log, n) = (Log::new(), signal(0));
    let before = live_count();
    let (scope, _) = Scope::new(|| {
        effect(move || log.push(n()));
        on_cleanup(|| panic!("outer"));
        Scope::new(|| on_cleanup(|| panic!("inner")));
        signal(Bad);
    });
    scope.dispose();
    assert_eq!(live_count(), before);
    n.set(1);
    let messages: Vec<_> = frame().panics.into_iter().map(|p| p.message).collect();
    assert_eq!(messages, ["value", "inner", "outer"]);
    assert_eq!(log.take(), [0]);
}

#[test]
fn using_something_that_is_gone_says_so() {
    let (scope, (count, double, line)) = Scope::new(|| (signal(0), derived(|| 2), line!()));
    scope.dispose();
    for message in [panic_message(|| read(count())), panic_message(|| read(double()))] {
        assert!(message.contains(&format!("scopes.rs:{line}:")), "{message}");
        assert!(message.contains("is gone"), "{message}");
    }
    let (outer, inner) = Scope::new(|| Scope::new(|| ()).0);
    outer.dispose();
    assert!(panic_message(|| inner.run(|| read(signal(1)))).contains("is gone"));
}

#[test]
fn a_cleanup_can_remove_its_own_scope() {
    let (log, n, slot) = (Log::new(), signal(0), Rc::new(Cell::new(None::<Scope>)));
    let own = slot.clone();
    let (scope, _) = Scope::new(|| {
        effect(move || {
            log.push(n());
            let own = own.clone();
            on_cleanup(move || own.take().unwrap().dispose());
        })
    });
    slot.set(Some(scope));
    n.set(1);
    assert!(frame().panics.is_empty());
    assert_eq!(log.take(), [0]);
}

#[test]
fn a_cleanup_does_not_run_its_own_effect_again() {
    let (n, closed) = (signal(0), signal(0));
    effect(move || {
        read((n(), closed()));
        on_cleanup(move || closed.update(|c| *c += 1));
    });
    n.set(1);
    assert_eq!(frame().deliveries, 1);
    assert_eq!(closed(), 1);
}

#[test]
fn a_cleanup_follows_nothing_and_what_it_makes_stays() {
    let (log, n, other, close) = (Log::new(), signal(0), signal(0), signal(false));
    let cleanup = move || {
        other();
        effect(move || log.push(n()));
    };
    let slot = Cell::new(Some(Scope::new(|| on_cleanup(cleanup)).0));
    effect(move || {
        if close() {
            slot.take().unwrap().dispose()
        }
    });
    close.set(true);
    frame();
    other.set(1);
    assert_eq!(frame().deliveries, 0);
    close.set(false);
    n.set(1);
    frame();
    assert_eq!(log.take(), [0, 1]);
}

#[test]
fn a_scope_that_panics_while_it_is_built_is_gone() {
    let (log, n) = (Log::new(), signal(0));
    let before = live_count();
    let message = panic_message(|| {
        Scope::new(|| {
            effect(move || log.push(n()));
            panic!("half built")
        });
    });
    assert_eq!((message.as_str(), live_count()), ("half built", before));
    n.set(1);
    frame();
    assert_eq!(log.take(), [0]);
}

#[test]
fn a_cleanup_can_use_what_its_scope_made() {
    let log = Log::new();
    let (scope, _) = Scope::new(|| {
        let volume = signal(5);
        let double = derived(move || volume() * 2);
        on_cleanup(move || log.push((volume(), double())));
    });
    scope.dispose();
    assert!(frame().panics.is_empty());
    assert_eq!(log.take(), [(5, 10)]);
}

#[test]
fn nothing_can_be_added_to_a_scope_that_is_going_away() {
    let slot = Rc::new(Cell::new(None::<Scope>));
    let own = slot.clone();
    let before = live_count();
    let (outer, inner) = Scope::new(|| {
        Scope::new(|| on_cleanup(move || own.take().unwrap().run(|| read(signal(1))))).0
    });
    slot.set(Some(inner));
    outer.dispose();
    assert_eq!(live_count(), before);
    assert!(frame().panics[0].message.contains("is gone"));
}

#[test]
fn a_dropped_value_follows_nothing() {
    struct Handle(Signal<i32>);
    impl Drop for Handle {
        fn drop(&mut self) {
            read(self.0())
        }
    }
    let (close, other) = (signal(false), signal(0));
    let slot = Cell::new(Some(Scope::new(|| signal(Handle(other))).0));
    effect(move || {
        if close() {
            slot.take().unwrap().dispose()
        }
    });
    close.set(true);
    frame();
    other.set(1);
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn an_effect_does_not_follow_what_a_scope_in_it_reads() {
    let n = signal(0);
    effect(move || read(Scope::new(|| n() * 2)));
    n.set(1);
    assert_eq!(frame().deliveries, 0);
}

#[test]
fn a_cleanup_gets_the_value_from_before_the_change() {
    let (log, song, slot) = (Log::new(), signal(1), Rc::new(Cell::new(None::<Derived<i32>>)));
    let title = slot.clone();
    let selected = derived(move || {
        let title = title.clone();
        on_cleanup(move || log.push(title.get().unwrap()()));
        song()
    });
    let title = derived(move || selected() * 10);
    slot.set(Some(title));
    effect(move || read(title()));
    song.set(2);
    let panics = frame().panics;
    assert!(panics.is_empty(), "{panics:?}");
    assert_eq!(log.take(), [10]);
}

#[test]
fn a_derived_that_removes_its_own_scope_drops_its_closure_inside_contain() {
    struct PanicsOnDrop;
    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            panic!("closure dropped");
        }
    }
    let (n, slot) = (signal(0), Rc::new(Cell::new(None::<Scope>)));
    let own = slot.clone();
    let (scope, d) = Scope::new(|| {
        let guard = PanicsOnDrop;
        derived(move || {
            let _ = &guard;
            if n() == 1 {
                own.take().unwrap().dispose();
            }
            n()
        })
    });
    slot.set(Some(scope));
    read(d());
    n.set(1);
    read(d());
    let report = frame();
    assert_eq!(report.panics.len(), 1);
    assert_eq!(report.panics[0].message, "closure dropped");
}
