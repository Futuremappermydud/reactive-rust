//! Milestone 6 desktop tests: scope pause/resume (screen sleep/wake), component panic error
//! cards, handler panic containment, `Raw`, and desktop stand-ins for `Screen`, `Floating`,
//! `SetupTab`, and `mount`.

use reactive_quest::{live_count, prelude::*, testing};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn paused_screen_sleeps_and_catches_up_in_one_frame_on_resume() {
    let count = signal(0);
    let before = live_count();
    let runs = Rc::new(Cell::new(0usize));
    let runs_c = runs.clone();

    let ui = testing::mount(move || {
        let r = runs_c.clone();
        effect(move || {
            let _ = count();
            r.set(r.get() + 1);
        });
        ui! {
            Column {
                Label("Count: {count}")
            }
        }
    });

    assert_eq!(runs.get(), 1);
    assert!(ui.has_text("Count: 0"));

    // Close/sleep the screen.
    ui.pause();
    assert!(ui.is_paused());

    // Changes while sleeping keep their values in the signal, but effects do not run.
    count.set(1);
    count.set(2);
    count.set(42);
    let slept = ui.frame();
    assert_eq!(slept.deliveries, 0);
    assert_eq!(runs.get(), 1);
    assert!(ui.has_text("Count: 0"));

    // Reopen/wake: catches up in one frame with the latest value (42), not intermediate values.
    let woke = ui.resume();
    assert!(!ui.is_paused());
    assert!(woke.deliveries >= 1);
    assert_eq!(runs.get(), 2);
    assert!(ui.has_text("Count: 42"));

    ui.unmount();
    assert_eq!(live_count(), before);
}

#[component]
fn BrokenWidget(explode: bool) -> impl View {
    if explode {
        panic!("kaboom inside widget");
    }
    ui! { Label("Widget OK") }
}

#[component]
fn HealthyCounter() -> impl View {
    let n = signal(0);
    ui! {
        Column {
            Label("Healthy: {n}")
            PrimaryButton("Inc", on_click: || n += 1)
        }
    }
}

#[test]
fn component_panic_renders_error_card_while_siblings_keep_working() {
    let before = live_count();
    let ui = testing::mount(|| {
        ui! {
            Column {
                BrokenWidget(true)
                HealthyCounter()
            }
        }
    });

    // The broken component turned into a readable error card naming the component and panic.
    assert!(ui.contains_text("BrokenWidget error: kaboom inside widget"));
    assert!(!ui.has_text("Widget OK"));

    // The panic was recorded in the frame report.
    let report = ui.frame();
    assert_eq!(report.panics.len(), 1);
    assert!(report.panics[0].message.contains("BrokenWidget"));
    assert!(report.panics[0].message.contains("kaboom inside widget"));

    // The sibling component still works normally.
    assert!(ui.has_text("Healthy: 0"));
    ui.find("Inc").click();
    ui.find("Inc").click();
    assert!(ui.has_text("Healthy: 2"));

    ui.unmount();
    assert_eq!(live_count(), before);
}

#[test]
fn dynamic_branch_panic_recovers_cleanly_when_branch_changes() {
    let bad = signal(false);
    let before = live_count();

    let ui = testing::mount(move || {
        ui! {
            Column {
                if bad() {
                    BrokenWidget(true)
                } else {
                    Label("Safe branch")
                }
            }
        }
    });

    assert!(ui.has_text("Safe branch"));

    bad.set(true);
    let report = ui.frame();
    assert!(ui.contains_text("BrokenWidget error: kaboom inside widget"));
    assert_eq!(report.panics.len(), 1);

    // Switching back removes the error card cleanly.
    bad.set(false);
    let report2 = ui.frame();
    assert!(report2.panics.is_empty());
    assert!(ui.has_text("Safe branch"));
    assert!(!ui.contains_text("BrokenWidget error"));

    ui.unmount();
    assert_eq!(live_count(), before);
}

#[test]
fn handler_panic_is_caught_and_button_keeps_working() {
    let clicks = signal(0);
    let before = live_count();

    let ui = testing::mount(move || {
        ui! {
            Column {
                Label("Clicks: {clicks}")
                PrimaryButton("Tap", on_click: || {
                    let next = clicks.peek() + 1;
                    clicks.set(next);
                    if next == 1 {
                        panic!("first click boom");
                    }
                })
            }
        }
    });

    ui.find("Tap").click();
    assert!(ui.has_text("Clicks: 1"));
    // Second click still works after the first click panicked.
    ui.find("Tap").click();
    assert!(ui.has_text("Clicks: 2"));

    ui.unmount();
    assert_eq!(live_count(), before);
}

#[test]
fn raw_element_lays_out_and_invokes_builder() {
    let before = live_count();
    let called = Rc::new(RefCell::new(0usize));
    let called_c = called.clone();

    let ui = testing::mount_in(Size::new(100.0, 100.0), move || {
        let c = called_c.clone();
        ui! {
            Panel(padding: 2, width: 40, height: 30) {
                Raw(move |_parent| { *c.borrow_mut() += 1; }, width: 20, height: 10)
            }
        }
    });

    assert_eq!(*called.borrow(), 1);
    let panel = &ui.children()[0];
    let raw_node = &panel.children()[0];
    assert_eq!(raw_node.rect(), Rect::new(2.0, 2.0, 20.0, 10.0));

    ui.unmount();
    assert_eq!(live_count(), before);
}

#[test]
fn desktop_screen_floating_setup_tab_and_mount_standins_compile_and_behave() {
    let screen = Screen::new("Tools", || ui! { Label("Main") })
        .left(|| ui! { Label("Left") })
        .right(|| ui! { Label("Right") });
    screen.add_to_mod_menu("Open tools");
    assert_eq!(screen.title(), "Tools");
    assert!(!screen.is_open());
    screen.open();
    assert!(screen.is_open());
    screen.close();
    assert!(!screen.is_open());

    let handle = Floating::new(60.0, 40.0, || ui! { Label("World") })
        .at(0.0, 1.5, 2.0)
        .rotation(0.0, 15.0, 0.0)
        .radius(0.0)
        .show();
    assert!(handle.is_alive());
    // Dropping a cloned handle does not unmount.
    let copy = handle.clone();
    drop(copy);
    assert!(handle.is_alive());
    handle.unmount();
    assert!(!handle.is_alive());

    let tab = SetupTab::new("Speed", || ui! { Label("Fast") });
    tab.add();
    assert_eq!(tab.name(), "Speed");

    let badge = mount((), || ui! { Label("New!", color: RED) });
    assert!(badge.is_alive());
    badge.unmount();
    assert!(!badge.is_alive());
}

#[test]
fn raw_failure_reports_error_and_keeps_siblings() {
    let ui = testing::mount(|| {
        ui! {
            Column {
                Raw(|_| panic!("raw setup failed"))
                Label("sibling")
            }
        }
    });
    assert!(ui.contains_text("Raw error: raw setup failed"));
    assert!(ui.has_text("sibling"));
    assert_eq!(ui.frame().panics.len(), 1);
}
