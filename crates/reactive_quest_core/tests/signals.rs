mod common;
use common::{Log, panic_message};
use reactive_quest_core::{Signal, effect, frame, signal};

#[test]
fn reads_and_writes() {
    let count = signal(1);
    count.set(2);
    count.update(|n| *n += 1);
    assert_eq!((count(), count.get(), count.peek(), count.with(|n| n * 2)), (3, 3, 3, 6));
}

#[test]
fn works_like_a_value() {
    let (mut count, mut name) = (signal(3), signal(String::from("Beat")));
    count += 4;
    count -= 1;
    count *= 3;
    count /= 2;
    name += " Saber";
    let (on, speed) = (signal(false), signal(1.5));
    on.toggle();
    assert!(on());
    on.toggle();
    assert!(!on());
    assert_eq!(format!("{name}: {count} at {speed:.2}x"), "Beat Saber: 9 at 1.50x");
}

#[test]
fn copies_are_the_same_signal() {
    let (a, other) = (signal(1), signal(1));
    let b = a;
    b.set(5);
    assert_eq!(a(), 5);
    assert!(a == b && a != other);
}

#[test]
fn reading_and_changing_at_once_says_so() {
    let songs = signal(vec![1, 2]);
    let message = panic_message(|| songs.with(|_| songs.update(|s| s.clear())));
    assert!(message.contains("signals.rs:"), "{message}");
    assert!(message.contains("was changed while `with` was reading it"), "{message}");
    let message = panic_message(|| songs.update(|s| s.push(songs().len())));
    assert!(message.contains("was read while `update` was changing it"), "{message}");
    songs.update(|s| s.push(3));
    assert_eq!(songs(), [1, 2, 3]);
}

#[test]
fn old_values_may_use_signals_when_they_drop() {
    struct Handle(Signal<i32>);
    impl PartialEq for Handle {
        fn eq(&self, _: &Self) -> bool {
            false
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            self.0.update(|n| *n += 1)
        }
    }
    let closed = signal(0);
    let open = signal(Some(Handle(closed)));
    open.set(None);
    assert_eq!(closed(), 1);
}

#[test]
fn a_panic_halfway_through_an_update_still_tells_everyone() {
    let (log, list) = (Log::new(), signal(vec![1]));
    effect(move || log.push(list.with(Vec::len)));
    panic_message(|| {
        list.update(|list| {
            list.push(2);
            panic!("halfway")
        })
    });
    frame();
    assert_eq!(log.take(), [1, 2]);
}

#[test]
fn changing_inside_update_blames_update() {
    let list = signal(vec![1]);
    let message = panic_message(|| list.update(|_| list.set(vec![2])));
    assert!(message.contains("was changed while `update` was changing it"), "{message}");
    let message = panic_message(|| list.update(|_| list.update(|l| l.push(2))));
    assert!(message.contains("was changed while `update` was changing it"), "{message}");
}

#[test]
fn set_drops_old_value_without_tracking() {
    struct ReadsOnDrop(Signal<i32>);
    impl PartialEq for ReadsOnDrop {
        fn eq(&self, _: &Self) -> bool {
            false
        }
    }
    impl Drop for ReadsOnDrop {
        fn drop(&mut self) {
            let _ = self.0();
        }
    }
    let (other, holder) = (signal(0), signal(None::<ReadsOnDrop>));
    let trigger = signal(false);
    holder.set(Some(ReadsOnDrop(other)));
    effect(move || {
        if trigger() {
            holder.set(None);
        }
    });
    trigger.set(true);
    frame();
    other.set(1);
    assert_eq!(frame().deliveries, 0);
}
