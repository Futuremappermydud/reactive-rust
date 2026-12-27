mod common;
use common::Log;
use reactive_quest_core::{Scope, effect, frame, signal};
use std::thread::spawn;

#[test]
fn values_from_another_thread_arrive_with_the_frame() {
    let (log, progress) = (Log::new(), signal(0));
    effect(move || log.push(progress()));
    let remote = progress.remote();
    spawn(move || {
        for i in 1..=100 {
            remote.set(i)
        }
    })
    .join()
    .unwrap();
    assert_eq!(progress(), 0);
    frame();
    assert_eq!(log.take(), [0, 100]);
}

#[test]
fn a_bad_update_does_not_lose_the_others() {
    let list = signal(vec![0]);
    let remote = list.remote();
    spawn(move || {
        remote.update(|l| l.push(1));
        remote.update(|l| l[9] = 9);
        remote.update(|l| l.push(2));
    })
    .join()
    .unwrap();
    assert_eq!(frame().panics.len(), 1);
    assert_eq!(list(), [0, 1, 2]);
}

#[test]
fn late_values_are_ignored() {
    let (scope, remote) = Scope::new(|| signal(0).remote());
    scope.dispose();
    remote.set(1);
    assert!(frame().panics.is_empty());
}

#[test]
fn an_update_can_send_another_one() {
    let count = signal(0);
    let remote = count.remote();
    let again = remote.clone();
    remote.update(move |_| again.set(5));
    frame();
    assert_eq!(count(), 0);
    frame();
    assert_eq!(count(), 5);
}
