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
