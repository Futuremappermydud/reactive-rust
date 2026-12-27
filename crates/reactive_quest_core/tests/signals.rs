mod common;
use common::panic_message;
use reactive_quest_core::{Signal, signal};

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
