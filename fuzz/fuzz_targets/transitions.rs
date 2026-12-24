//! Any sequence of public calls, checked against exact counts and the dense
//! reference model. Rejected calls must change nothing.
#![no_main]

use libfuzzer_sys::fuzz_target;
use std::collections::BTreeMap;
use sublime::{Config, Error, Growth, Mode, SublimeCms};

#[path = "../../src/testing/oracle.rs"]
mod oracle;
use oracle::{Dense, Shape};

fuzz_target!(|data: &[u8]| {
    let [shape, first, seed, ops @ ..] = data else {
        return;
    };
    let first = 2 + u64::from(*first);
    let (growth, policy) = match shape % 4 {
        0 => (Growth::Fixed, None),
        1 => (Growth::Linear { first }, Some((first, 2))),
        _ => (Growth::Sqrt { first }, Some((first, 4))),
    };
    let keep = shape & 4 == 0;
    let config = Config {
        width: 16 << (shape >> 3 & 1),
        depth: 1 + usize::from(shape >> 4) % 3,
        seed: u64::from(*seed),
        growth,
        mode: if keep {
            Mode::Turnstile
        } else {
            Mode::InsertOnly
        },
    };
    let shape = Shape {
        width: config.width,
        depth: config.depth,
        seed: config.seed,
        policy,
        keep,
    };
    let mut sketch = SublimeCms::new(config).unwrap();
    let mut dense = Dense::new(shape);
    let mut truth = BTreeMap::<u64, u64>::new();
    for &[code, key] in ops.as_chunks::<2>().0 {
        let key = u64::from(key);
        match code {
            // Bursts reach large counters within a short input.
            burst @ 0..=127 => {
                for _ in 0..=burst / 4 {
                    sketch.insert(key).unwrap();
                    dense.insert(key);
                    *truth.entry(key).or_default() += 1;
                }
            }
            burst @ 128..=239 => {
                for _ in 0..=(burst - 128) / 4 {
                    remove(&mut sketch, &mut dense, &mut truth, key);
                }
            }
            240..=250 => sketch.retune().unwrap(),
            251..=253 => sketch.validate().unwrap(),
            _ => {
                sketch.clear().unwrap();
                dense = Dense::new(shape);
                truth.clear();
            }
        }
        assert_eq!(sketch.estimate(key), dense.estimate(key));
    }
    sketch.validate().unwrap();
    assert_eq!((sketch.total(), sketch.width()), (dense.total, dense.width));
    for key in 0..=255 {
        let estimate = sketch.estimate(key);
        assert_eq!(estimate, dense.estimate(key));
        assert!(estimate >= truth.get(&key).copied().unwrap_or(0));
    }
});

fn remove(sketch: &mut SublimeCms, dense: &mut Dense, truth: &mut BTreeMap<u64, u64>, key: u64) {
    if sketch.config().mode == Mode::InsertOnly {
        assert_eq!(sketch.remove_known(key), Err(Error::DeleteDisabled));
    } else if let Some(count) = truth.get_mut(&key) {
        *count -= 1;
        if *count == 0 {
            truth.remove(&key);
        }
        sketch.remove_known(key).unwrap();
        dense.remove(key);
    } else if sketch.total() == 0 || sketch.estimate(key) == 0 {
        assert_eq!(sketch.remove_known(key), Err(Error::Underflow));
    }
}
