# State Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build signals and everything that reacts to them, as a pure Rust crate that runs and tests on a computer, without a headset.

**Architecture:** Every signal, derived value, effect and scope is an entry in one table per thread, and the public types are small keys into it. Writing a signal only marks what depends on it. `frame()` then runs the marked effects, round after round, until nothing is left or a limit is reached.

**Tech Stack:** Rust `nightly-2026-08-13`, edition 2024, `slotmap` 1.

**Spec:** [2026-12-27-reactive-quest-design.md](../specs/2026-12-27-reactive-quest-design.md), milestone 2, with sections 2.4, 2.11, 5.2, 5.3, 5.9 and 5.10.

I ran the tests below against a throwaway engine, so they're known to compile and to be passable. I also broke that engine in 33 ways, one at a time, and the tests noticed every one.

## Global Constraints

- Pure Rust without `unsafe`: the crate starts with `#![forbid(unsafe_code)]`.
- The only dependency is `slotmap = "1"`.
- Rust `nightly-2026-08-13`, for the `unboxed_closures` and `fn_traits` features behind `count()`.
- The crate knows nothing about Unity or Beat Saber.
- Limits per frame: 100 rounds and 100,000 deliveries.
- State belongs to one thread, so tests can run in parallel. The whole process shares only two things: which thread `claim_thread` picked, and a counter that numbers the globals.
- The table is never borrowed while user code runs or a user's value is dropped, because that code may use signals itself. Only `with` and `update` on a signal hold a borrow, and only of that one value.
- Commit messages end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

**Not in this plan:** sleeping screens (milestone 6), async (8), the warning for signals read in a component's body (3), and writing `FrameReport` to the game's log (5).

## Review Focus

1. A derived value panics once, for example because a list is empty for a moment. The effects that read it should work again once there's something in the list (Task 3). My first throwaway engine got this wrong.
2. A signal is changed inside its own `with`, or read inside its own `update`. It should panic with a message that names the signal, not with "already borrowed" (Task 1).
3. The game calls the frame hook again while an effect is running, as Unity's `Canvas.ForceUpdateCanvases` does. The inner call should do nothing (Task 2).
4. A cleanup panics while a component is being removed. The rest of it should still go away, or its effects would run forever (Task 4). My engine got this wrong too.
5. A `Global` is read on another thread, or declared with `const` instead of `static`. The first should panic and point to `.remote()`. The second shouldn't compile, because every use would get its own value (Task 6).

## Files

From Task 2 on, paths are relative to `crates/reactive_quest_core/`.

| File | What's in it |
|---|---|
| `Cargo.toml`, `rust-toolchain.toml`, `rustfmt.toml`, `.gitignore` | The workspace |
| `crates/reactive_quest_core/src/lib.rs` | The public names |
| `crates/reactive_quest_core/src/runtime.rs` | The table, the links, marking, and `frame()` |
| `crates/reactive_quest_core/src/signal.rs` | `Signal` |
| `crates/reactive_quest_core/src/effect.rs` | `effect` |
| `crates/reactive_quest_core/src/derived.rs` | `Derived` |
| `crates/reactive_quest_core/src/scope.rs` | `Scope`, `on_cleanup`, `untracked` |
| `crates/reactive_quest_core/src/global.rs` | `Global` |
| `crates/reactive_quest_core/src/remote.rs` | `Remote` |
| `crates/reactive_quest_core/tests/` | One file per topic, and the helpers in `common/mod.rs` |

---

### Task 1: Signals

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `rustfmt.toml`, `.gitignore`, and in `crates/reactive_quest_core/`: `Cargo.toml`, `src/lib.rs`, `src/runtime.rs`, `src/signal.rs`
- Test: `crates/reactive_quest_core/tests/common/mod.rs`, `crates/reactive_quest_core/tests/signals.rs`

**Interfaces:**
- Produces, public:

```rust
pub struct Signal<T: 'static>;                      // Copy, not Send. Equal means "the same signal"
pub fn signal<T: 'static>(value: T) -> Signal<T>;

impl<T: 'static> Signal<T> {
    pub fn get(&self) -> T where T: Clone;          // what `count()` calls
    pub fn peek(&self) -> T where T: Clone;         // reads without following it (Task 2)
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R;
    pub fn set(&self, value: T) where T: PartialEq; // an equal value does nothing
    pub fn update(&self, f: impl FnOnce(&mut T));   // always counts as a change
}
impl Signal<bool> { pub fn toggle(&self); }
// Also: Fn() -> T, Display and Debug (both pass formatting on), and += -= *= /=
```

- Produces, inside the crate:

```rust
// runtime.rs
slotmap::new_key_type! { pub(crate) struct Key; }
pub(crate) enum Kind { Scope, Signal, Derived, Effect }
pub(crate) fn rt() -> &'static Runtime;             // this thread's table, made on first use
impl Runtime {
    pub fn add(&self, kind: Kind, made_at: &'static Location<'static>, value: Option<Rc<dyn Any>>, parent: Key) -> Key;
}
```

- [ ] **Step 1: Create the workspace**

`git switch -c state-engine`. If the design and the plans aren't committed yet, they go in first:

```bash
git add docs/superpowers/specs docs/superpowers/plans
git commit -m "Add the design and the first two plans"
```

Then:

```toml
# Cargo.toml
[workspace]
members = ["crates/*"]
exclude = ["spikes"]
resolver = "3"
```

```toml
# rust-toolchain.toml
[toolchain]
channel = "nightly-2026-08-13"
components = ["rustfmt", "clippy"]
```

```toml
# crates/reactive_quest_core/Cargo.toml
[package]
name = "reactive_quest_core"
version = "0.0.0"
edition = "2024"
license = "MIT"
publish = false

[dependencies]
slotmap = "1"
```

```rust
// crates/reactive_quest_core/src/lib.rs
//! Signals, and everything that reacts to them.
#![forbid(unsafe_code)]
#![feature(unboxed_closures, fn_traits)]
```

`.gitignore` holds `/target` and `.DS_Store`. `rustfmt.toml` holds `use_small_heuristics = "Max"`, which keeps short closures and struct literals on one line.

- [ ] **Step 2: Write the test helpers and the signal tests**

`tests/common/mod.rs`:

```rust
#![allow(dead_code)]
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
};

/// A list that effects write to and tests read. It's `Copy`, so closures can just use it.
pub struct Log<T: 'static>(&'static RefCell<Vec<T>>);
impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Log<T> {}
impl<T> Log<T> {
    pub fn new() -> Self {
        Log(Box::leak(Box::default()))
    }
    pub fn push(&self, value: T) {
        self.0.borrow_mut().push(value)
    }
    pub fn take(&self) -> Vec<T> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

/// Reads a value and ignores it.
pub fn read<T>(_: T) {}

pub fn panic_message(f: impl FnOnce()) -> String {
    let panic = catch_unwind(AssertUnwindSafe(f)).expect_err("it should have panicked");
    panic
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_else(|| panic.downcast_ref::<&str>().unwrap().to_string())
}
```

`tests/signals.rs`:

```rust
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
```

And one that must not compile. It goes on `Signal` itself, as soon as that exists:

````rust
/// ```compile_fail,E0277
/// let count = reactive_quest_core::signal(0);
/// std::thread::spawn(move || count.set(1));
/// ```
````

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -p reactive_quest_core`
Expected: it doesn't compile, with `unresolved imports` for `Signal` and `signal`.

- [ ] **Step 4: Implement the table in `runtime.rs` and `Signal` in `signal.rs`**

- The table is a `RefCell<SlotMap<Key, Node>>`. Each value sits in its own `Rc<RefCell<T>>` outside the table's borrow.
- `rt()` returns a `Box::leak`ed runtime from a `thread_local!`. It's never freed, because a value dropped at the end of a thread may still use signals.
- `Signal` holds its key and the line that made it. Everything that can panic is `#[track_caller]`, except the `count()` form, where Rust doesn't allow it.
- `set` takes the old value out and drops it after the borrow has ended.
- `+=` and friends read with `peek`, so an effect that says `runs += 1` doesn't follow `runs`.
- The two messages, word for word:
  - ``the signal made at {line} was changed while `with` was reading it``
  - ``the signal made at {line} was read while `update` was changing it``

- [ ] **Step 5: Run the tests**

Run: `cargo test -p reactive_quest_core`
Expected: 5 tests and 1 doc test pass.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock rust-toolchain.toml rustfmt.toml .gitignore crates
git commit -m "Add signals"
```

---

### Task 2: Effects and the frame step

**Files:**
- Create: `src/effect.rs`, `src/scope.rs` (only `untracked` for now)
- Modify: `src/runtime.rs`, `src/signal.rs`, `src/lib.rs`
- Test: `tests/effects.rs`

**Interfaces:**
- Consumes: `rt()`, `Runtime::add`, `Signal` from Task 1.
- Produces, public:

```rust
pub fn effect(f: impl FnMut() + 'static);           // runs now, then in a frame after each change
pub fn untracked<R>(f: impl FnOnce() -> R) -> R;
pub fn frame() -> FrameReport;                      // call it once per frame
impl<T: 'static> Signal<T> {
    pub fn on_change(&self, f: impl FnMut(T) + 'static) where T: Clone;
}

#[derive(Debug, Default)]
pub struct FrameReport {
    pub rounds: usize,
    pub deliveries: usize,                          // effects that ran
    pub cut_off: bool,                              // a limit was reached (Task 5)
    pub unsettled: Vec<&'static Location<'static>>, // the signals that kept changing (Task 5)
    pub panics: Vec<Panic>,
}
#[derive(Debug)]
pub struct Panic { pub made_at: &'static Location<'static>, pub message: String }

#[doc(hidden)]
pub fn live_count() -> usize;                       // table entries, not counting the root
```

- Produces, inside the crate:

```rust
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(crate) enum State { Clean, Check, Dirty }
impl Runtime {
    pub fn within<R>(&self, reader: Option<Key>, owner: Key, f: impl FnOnce() -> R) -> R;
    pub fn track(&self, source: Key);
    pub fn changed(&self, key: Key);
    pub fn refresh(&self, key: Key) -> bool;
    pub fn dispose(&self, key: Key);
}
```

- [ ] **Step 1: Write the tests**

`tests/effects.rs`:

```rust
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
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p reactive_quest_core --test effects`
Expected: it doesn't compile, with `unresolved imports` for `effect`, `frame`, `live_count` and `untracked`.

- [ ] **Step 3: Implement it**

How the parts work together:

- **Reading** (`track`) links the signal and the current reader, if there is one. A node keeps its readers in a `BTreeSet`, so reading twice links once and unlinking is cheap. It keeps what it read in a `Vec`, in reading order.
- **Writing** (`changed`) and **bringing up to date** (`refresh`) are the heart of it, so here they are in full:

```rust
/// Marks everything that depends on `key`. Direct readers must run. Whatever reads those must check first.
pub fn changed(&self, key: Key) {
    let mut nodes = self.nodes.borrow_mut();
    let Some(node) = nodes.get(key) else { return };
    let mut todo: Vec<_> = node.readers.iter().map(|&reader| (reader, State::Dirty)).collect();
    while let Some((key, state)) = todo.pop() {
        let Some(node) = nodes.get_mut(key) else { continue };
        if node.state >= state {
            continue;
        }
        let was_clean = node.state == State::Clean;
        node.state = state;
        if was_clean {
            if node.kind == Kind::Effect {
                self.queue.borrow_mut().insert((node.order, key));
            }
            todo.extend(node.readers.iter().map(|&reader| (reader, State::Check)));
        }
    }
}

/// Brings a derived value or an effect up to date. Returns whether it ran.
pub fn refresh(&self, key: Key) -> bool {
    if self.state(key) == State::Check {
        // In the order they were read. A source that comes out different marks us `Dirty`.
        let sources = self.nodes.borrow()[key].sources.clone();
        for source in sources {
            if self.is_derived(source) {
                self.refresh(source);
            }
            if self.state(key) == State::Dirty {
                break;
            }
        }
    }
    let must_run = self.state(key) == State::Dirty;
    self.set_state(key, State::Clean);
    if must_run {
        self.run(key);
    }
    must_run
}
```

- `state`, `set_state` and `is_derived` are one-line lookups that also cope with a key that's gone.
- `run` first clears the node: remove what it made (newest first), run its cleanups (newest first), unlink it from what it read. If a cleanup removed the node itself, it stops there. Then it runs the closure with the node as both reader and owner. For a derived value whose result is different, it calls `changed`.
- `within` puts the previous reader and owner back even if `f` panics.
- **`frame()`** takes the whole queue as one round, runs it in the order things were made, and repeats until the queue is empty. An effect that gets marked while it's still waiting in this round isn't queued twice.
- Each run sits in a `catch_unwind`. A panic goes into `panics` and counts as a delivery. The effect stays, with the links it had made up to then.
- If `frame()` is called while a frame is running, it returns an empty report.
- `on_change` is an effect that reads the signal, skips the first run, and calls `f` untracked.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p reactive_quest_core`
Expected: all of `signals` (5) and `effects` (10) pass.

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "Add effects and the frame step"
```

---

### Task 3: Derived values

**Files:**
- Create: `src/derived.rs`
- Modify: `src/lib.rs`
- Test: `tests/derived.rs`, `tests/random_graphs.rs`

**Interfaces:**
- Consumes: `Runtime::add`, `track`, `refresh` and `changed` from Task 2.
- Produces:

```rust
pub struct Derived<T: 'static>;                     // Copy, not Send
pub fn derived<T: PartialEq + 'static>(f: impl Fn() -> T + 'static) -> Derived<T>;
impl<T: 'static> Derived<T> {
    pub fn get(&self) -> T where T: Clone;          // what `total()` calls
    pub fn peek(&self) -> T where T: Clone;
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R;
    pub fn on_change(&self, f: impl FnMut(T) + 'static) where T: Clone;
}
// Also: Fn() -> T and Display
```

- [ ] **Step 1: Write the tests**

`tests/derived.rs`:

```rust
mod common;
use common::{Log, panic_message, read};
use reactive_quest_core::{derived, effect, frame, signal};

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
```

`tests/random_graphs.rs`, which finds the mistakes nobody thought of:

```rust
//! Builds random graphs, changes them at random, and compares them with working everything out from scratch.
use reactive_quest_core::{derived, effect, frame, signal};
use std::{cell::Cell, rc::Rc};

/// Small on purpose: a failure can be repeated from its seed.
struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

/// The rule every derived value follows. Which inputs it reads depends on the first one.
fn rule([a, b, c]: [usize; 3], read: &dyn Fn(usize) -> usize) -> usize {
    (if read(a) < 2 { read(b) } else { read(c) + 1 }) % 4
}
fn from_scratch(i: usize, signals: &[usize], inputs: &[[usize; 3]]) -> usize {
    if i < signals.len() {
        return signals[i];
    }
    rule(inputs[i - signals.len()], &|i| from_scratch(i, signals, inputs))
}

#[test]
fn random_graphs_match_working_it_out_from_scratch() {
    for seed in 0..300 {
        let mut random = Random(seed);
        let (signals, mut now) = ([(); 4].map(|_| signal(0)), [0; 4]);
        let mut nodes: Vec<Rc<dyn Fn() -> usize>> =
            signals.iter().map(|&s| Rc::new(s) as _).collect();
        let (mut inputs, mut runs) = (vec![], vec![]);
        for _ in 0..8 {
            let (from, input, ran) =
                (nodes.clone(), [(); 3].map(|_| random.below(nodes.len())), Rc::new(Cell::new(0)));
            inputs.push(input);
            runs.push(ran.clone());
            nodes.push(Rc::new(derived(move || {
                ran.update(|n| n + 1);
                rule(input, &|i| from[i]())
            })));
        }
        let effects: Vec<_> = (0..4)
            .map(|_| {
                let (i, seen) = (random.below(nodes.len()), Rc::new(Cell::new((0, 0))));
                let (node, sees) = (nodes[i].clone(), seen.clone());
                effect(move || sees.set((node(), sees.get().1 + 1)));
                (i, seen)
            })
            .collect();
        for step in 0..20 {
            for _ in 0..=random.below(3) {
                let (i, value) = (random.below(4), random.below(4));
                signals[i].set(value);
                now[i] = value;
            }
            let before: Vec<_> = effects.iter().map(|(_, seen)| seen.get()).collect();
            runs.iter().for_each(|ran| ran.set(0));
            let peeked = random.below(2) == 0;
            if peeked {
                let i = random.below(nodes.len());
                assert_eq!(nodes[i](), from_scratch(i, &now, &inputs), "seed {seed}, step {step}");
            }
            assert!(frame().panics.is_empty());
            for ((i, seen), before) in effects.iter().zip(before) {
                let (value, times) = seen.get();
                assert_eq!(value, from_scratch(*i, &now, &inputs), "seed {seed}, step {step}");
                let needed = peeked || *i < 4 || value != before.0;
                assert!(
                    times - before.1 <= needed as i32,
                    "seed {seed}, step {step}: an effect ran for nothing"
                );
            }
            assert!(
                runs.iter().all(|ran| ran.get() <= 1),
                "seed {seed}, step {step}: a derived value ran twice"
            );
        }
    }
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p reactive_quest_core --test derived --test random_graphs`
Expected: neither compiles, with an `unresolved import` for `derived`.

- [ ] **Step 3: Implement `derived` and `Derived` in `src/derived.rs`**

- It starts out `Dirty` and runs the first time someone reads it. Every read calls `refresh` first, so it's right even between frames.
- Keep the result as `Result<Rc<T>, String>`. With the `Rc`, `with` holds no borrow while it runs, so an input may change in the meantime.
- If `f` panics, the message becomes the result, and that counts as a different one. Every read panics with it again (`resume_unwind`) until an input changes. Letting the panic pass through `refresh` instead would leave the effects behind it marked but not in the queue, so they'd never run again.
- Share the `Fn`, `FnMut`, `FnOnce` and `Display` impls with `Signal` through one macro. `Global` needs them too.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p reactive_quest_core`
Expected: `derived` (6) and `random_graphs` (1) pass, and so do the earlier ones.

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "Add derived values"
```

---

### Task 4: Scopes

**Files:**
- Modify: `src/scope.rs`, `src/lib.rs`
- Test: `tests/scopes.rs`

**Interfaces:**
- Consumes: `Runtime::within`, `add` and `dispose` from Task 2.
- Produces, for components, `if` branches and rows in milestone 3:

```rust
pub struct Scope;                                   // dropping it does nothing, its parent still owns it
impl Scope {
    pub fn new<R>(f: impl FnOnce() -> R) -> (Scope, R); // everything made inside `f` belongs to it
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R;   // the same, later
    pub fn dispose(self);
}
pub fn on_cleanup(f: impl FnOnce() + 'static);      // runs when the current scope or effect run ends
```

- [ ] **Step 1: Write the tests**

`tests/scopes.rs`:

```rust
mod common;
use common::{Log, panic_message, read};
use reactive_quest_core::{Scope, Signal, derived, effect, frame, live_count, on_cleanup, signal};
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
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p reactive_quest_core --test scopes`
Expected: it doesn't compile, with `unresolved imports` for `Scope` and `on_cleanup`.

- [ ] **Step 3: Implement `Scope` and `on_cleanup` in `src/scope.rs`**

- A scope belongs to the scope or effect it was made in. Outside of any, that's the root, which is never removed.
- Take a removed entry out of the table first, and drop its value after the table's borrow has ended.
- Each cleanup and each dropped value gets its own `catch_unwind`. The panic goes into the next `FrameReport`, also when it happens between frames.
- Using something that's gone panics with `the signal made at {line} is gone, because the component it belonged to is gone`. For derived values it starts with `the derived value made at`. Making something inside a scope that's gone panics with `the component this belongs to is gone`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p reactive_quest_core`
Expected: `scopes` (8) passes, and so do the earlier ones.

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "Add scopes"
```

---

### Task 5: Limits

**Files:**
- Modify: `src/runtime.rs`, `src/lib.rs`
- Test: `tests/limits.rs`

**Interfaces:**
- Consumes: `frame()` and `FrameReport` from Task 2.
- Produces: `pub const MAX_ROUNDS: usize = 100;` and `pub const MAX_DELIVERIES: usize = 100_000;`. `cut_off` and `unsettled` get filled in.

- [ ] **Step 1: Write the tests**

`tests/limits.rs`:

```rust
mod common;
use common::{Log, read};
use reactive_quest_core::{effect, frame, signal};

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
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p reactive_quest_core --test limits a_frame`
Expected: FAIL, with `(100001, false)` on the left and `(100000, true)` on the right. Don't run the other test yet, because without a limit it never ends.

- [ ] **Step 3: Implement the limits in `frame()`**

- `changed` notes each signal that's written during a frame, and in which round.
- When a limit is reached, what's left goes back into the queue for the next frame, and `cut_off` is set.
- `unsettled` lists where the signals were made that were written in the last 10 rounds, in the order they were made. A signal that changed once at the start isn't part of the loop, so it isn't listed.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p reactive_quest_core`
Expected: `limits` (2) passes, and so do the earlier ones.

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "Stop endless update loops"
```

---

### Task 6: Globals and other threads

**Files:**
- Create: `src/global.rs`, `src/remote.rs`
- Modify: `src/runtime.rs`, `src/signal.rs`, `src/lib.rs`
- Test: `tests/globals.rs`, `tests/remote.rs`, `tests/main_thread.rs`

**Interfaces:**
- Consumes: `Signal`, `Runtime::within`, `frame()`.
- Produces:

```rust
pub struct Global<T: 'static>;                      // Sync, so it can be a `static`
pub const fn global<T>(init: fn() -> T) -> Global<T>;
impl<T: 'static> Global<T> {
    pub fn signal(&'static self) -> Signal<T>;      // made on first use, belongs to the root
    // get, peek, with, set, update, on_change and remote do the same as on `Signal`, with `&'static self`
}
// Also: Fn() -> T and Display, which take any `&self`

pub struct Remote<T: 'static>;                      // Clone, Send and Sync
impl<T: 'static> Signal<T> { pub fn remote(&self) -> Remote<T>; }
impl<T: 'static> Remote<T> {
    pub fn set(&self, value: T) where T: PartialEq + Send;
    pub fn update(&self, f: impl FnOnce(&mut T) + Send + 'static);
}

pub fn claim_thread();                              // `reactive_quest::init()` will call it
```

- [ ] **Step 1: Write the tests**

`tests/globals.rs`:

```rust
mod common;
use common::Log;
use reactive_quest_core::{Global, Scope, effect, frame, global};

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
}
```

`tests/remote.rs`:

```rust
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
```

`tests/main_thread.rs`:

```rust
//! `claim_thread` is for the whole process, so this file has only one test.
mod common;
use common::{panic_message, read};
use reactive_quest_core::{Global, claim_thread, frame, global};
use std::thread::spawn;

static SPEED: Global<f32> = global(|| 1.0);

#[test]
fn other_threads_are_told_to_use_remote() {
    claim_thread();
    let remote = SPEED.remote();
    let message = spawn(|| panic_message(|| read(SPEED()))).join().unwrap();
    assert!(message.contains(".remote()"), "{message}");
    spawn(move || remote.set(2.0)).join().unwrap();
    frame();
    assert_eq!(SPEED(), 2.0);
}
```

And one that must not compile, on `Global` itself:

````rust
/// ```compile_fail,E0716
/// const SPEED: reactive_quest_core::Global<f32> = reactive_quest_core::global(|| 1.0);
/// SPEED.set(2.0);
/// ```
````

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p reactive_quest_core --test globals --test remote --test main_thread`
Expected: none of them compiles, with errors about `Global`, `claim_thread` or `remote`.

- [ ] **Step 3: Implement it**

- A `Global` holds `init`, the line of its `static`, and a `OnceLock<usize>`. That takes a number from a process-wide counter on first use, and the runtime finds the signal by it. Together with `&'static self`, the lock is also what stops a `const` from compiling.
- `init` runs with the root as owner and nothing following it.
- A `Remote` holds the signal's key, the line that made it, and an `Arc<Mutex<…>>` inbox that belongs to the runtime. Values wait there until the next `frame()`, which applies them in order before the first round.
- Each one is applied inside a `catch_unwind`, so one bad update doesn't lose the rest. If the signal is gone, it's skipped.
- After `claim_thread()`, making a runtime on any other thread panics with ``signals only work on the main thread. Call `.remote()` there, and use what it returns on this thread``. Before that, every thread gets its own, which is what tests need.

- [ ] **Step 4: Run everything, with warnings as errors**

Run: `cargo test -p reactive_quest_core && cargo clippy -p reactive_quest_core --all-targets -- -D warnings && cargo fmt --check`
Expected: 40 tests and 2 doc tests pass, and the other two print nothing that needs a fix.

- [ ] **Step 5: Check it against the milestone**

| Milestone 2 says | Test |
|---|---|
| values with several inputs update once | `a_diamond_updates_once`, `random_graphs_match_working_it_out_from_scratch` |
| equal writes are ignored | `equal_writes_do_nothing` |
| effects can write signals | `an_effect_can_write_signals` |
| endless loops are cut off | `an_endless_loop_stops_after_100_rounds` |
| updates from other threads arrive | `values_from_another_thread_arrive_with_the_frame` |
| nothing is left behind after a scope goes away | `nothing_is_left_behind` |

- [ ] **Step 6: Commit**

```bash
git add crates
git commit -m "Add globals and updates from other threads"
```
