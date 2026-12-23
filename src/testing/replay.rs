//! Traces for `lake exe replay`, which runs the verified Lean definitions.

use super::oracle::Rng;
use super::{logical, turnstile};
use crate::vale::layout::{every_layout, Chunk};
use crate::vale::trits;
use crate::{Config, Growth, SublimeCms};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The trace and what the product answers to it.
#[derive(Default)]
struct Export {
    trace: String,
    answers: String,
}

fn join(values: impl IntoIterator<Item = u64>) -> String {
    let words: Vec<_> = values.into_iter().map(|v| v.to_string()).collect();
    words.join(" ")
}

impl Export {
    fn start(&mut self, config: Config) -> SublimeCms {
        let (kind, first) = match config.growth {
            Growth::Fixed => (0, 0),
            Growth::Sqrt { first } => (1, first),
            Growth::Linear { first } => (2, first),
        };
        let Config {
            width, depth, seed, ..
        } = config;
        writeln!(self.trace, "c {width} {depth} {seed} {kind} {first}").unwrap();
        SublimeCms::new(config).unwrap()
    }

    fn update(&mut self, s: &mut SublimeCms, add: bool, key: u64) {
        if add {
            s.insert(key).unwrap();
        } else {
            s.remove_known(key).unwrap();
        }
        writeln!(self.trace, "{} {key}", if add { '+' } else { '-' }).unwrap();
    }

    fn dump(&mut self, s: &SublimeCms) {
        self.trace.push_str("?\n");
        let state = logical(s);
        let level = state.levels.len() - 1;
        writeln!(
            self.answers,
            "state {} {} {level}",
            state.total, state.inserted
        )
        .unwrap();
        for row in state.levels.into_iter().flatten() {
            writeln!(self.answers, "{}", join(row)).unwrap();
        }
    }

    /// Random legal updates. Dumps after each one, or only when the width
    /// changes.
    fn churn(&mut self, config: Config, rng: &mut Rng, steps: u64, phase: u64, every: bool) {
        let mut s = self.start(config);
        let mut truth = BTreeMap::new();
        for step in 0..steps {
            let up = if (step / phase) & 1 == 0 { 8 } else { 2 };
            let key = rng.below(12) * rng.below(1 << 40);
            let width = s.width();
            if rng.below(10) < up || truth.is_empty() {
                self.update(&mut s, true, key);
                *truth.entry(key).or_insert(0) += 1;
            } else {
                let nth = rng.below(truth.len() as u64) as usize;
                let (&key, _) = truth.iter().nth(nth).unwrap();
                self.update(&mut s, false, key);
                *truth.get_mut(&key).unwrap() -= 1;
                truth.retain(|_, count| *count > 0);
            }
            if every || s.width() != width || step + 1 == steps {
                self.dump(&s);
            }
        }
    }

    fn chunks(&mut self, rng: &mut Rng) {
        for (i, layout) in every_layout().enumerate() {
            let (c, s) = (layout.counters(), layout.stub_bits());
            let spread = 1 + i as u64 % 14;
            let values: Vec<u64> = (0..c)
                .map(|_| rng.next() >> (64 - (s as u64 + rng.below(spread)).min(64)))
                .collect();
            let index = rng.below(1 << 32) as u32;
            let (kind, chunk) = match trits::pack(&layout, &values) {
                Some(chunk) => ("inline", chunk),
                None => {
                    let mut chunk: Chunk = trits::pack_low(&layout, &values);
                    layout.set_tail(&mut chunk, index);
                    ("tail", chunk)
                }
            };
            writeln!(self.trace, "p {c} {s} {index} {}", join(values)).unwrap();
            writeln!(self.answers, "{kind} true {}", join(chunk.0)).unwrap();
        }
    }
}

/// Run by `scripts/replay.sh`.
#[test]
#[ignore = "writes files for the Lean replay"]
fn export_traces() {
    let directory = std::env::var("SUBLIME_TRACE_DIR").expect("SUBLIME_TRACE_DIR");
    let mut rng = Rng::new(77);
    let mut export = Export::default();
    for i in 0..60 {
        let growth = match i % 5 {
            0 => Growth::Fixed,
            1 => Growth::Sqrt { first: 2 },
            2 => Growth::Sqrt { first: 3 },
            3 => Growth::Linear { first: 2 },
            _ => Growth::Linear { first: 5 },
        };
        let config = Config {
            seed: rng.next(),
            ..turnstile(16, 1 + i % 3, growth)
        };
        export.churn(config, &mut rng, 40, 20, true);
    }
    for growth in [Growth::Sqrt { first: 64 }, Growth::Linear { first: 100 }] {
        export.churn(turnstile(16, 3, growth), &mut rng, 6000, 1500, false);
    }
    export.chunks(&mut rng);
    let path = std::path::Path::new(&directory);
    std::fs::write(path.join("trace"), export.trace).unwrap();
    std::fs::write(path.join("rust"), export.answers).unwrap();
}
