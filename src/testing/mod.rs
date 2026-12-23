//! Tests that need access to the logical counters of every level.

pub(crate) mod oracle;
mod replay;
mod soak;
mod transitions;
mod tuning;
mod workload;

use crate::{Config, Growth, Mode, SublimeCms};
use oracle::{Dense, Event, Shape};
use std::collections::BTreeMap;

/// One, or `sparse` under Miri, which is hundreds of times slower. Loops use it
/// as a step so that Miri still samples the whole range.
pub(crate) const fn stride(sparse: usize) -> usize {
    if cfg!(miri) {
        sparse
    } else {
        1
    }
}

/// Everything that must survive a failed or purely physical operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Logical {
    pub total: u64,
    pub inserted: u64,
    pub width: usize,
    /// Rows of every retained level, narrowest first, live level last.
    pub levels: Vec<Vec<Vec<u64>>>,
}

pub(crate) fn logical(s: &SublimeCms) -> Logical {
    let levels = s.history.iter().chain(std::iter::once(&s.active));
    Logical {
        total: s.total,
        inserted: s.inserted,
        width: s.width(),
        levels: levels
            .map(|level| {
                (0..level.depth())
                    .map(|row| {
                        (0..level.width())
                            .map(|slot| level.get(row, slot).unwrap())
                            .collect()
                    })
                    .collect()
            })
            .collect(),
    }
}

pub(crate) fn shape(config: Config) -> Shape {
    Shape {
        width: config.width,
        depth: config.depth,
        seed: config.seed,
        policy: match config.growth {
            Growth::Fixed => None,
            Growth::Sqrt { first } => Some((first, 4)),
            Growth::Linear { first } => Some((first, 2)),
        },
        keep: config.mode == Mode::Turnstile,
    }
}

pub(crate) fn turnstile(width: usize, depth: usize, growth: Growth) -> Config {
    Config {
        width,
        depth,
        growth,
        mode: Mode::Turnstile,
        ..Config::default()
    }
}

/// The product, both reference models and exact counts, stepped together.
#[derive(Clone)]
pub(crate) struct Trio {
    pub sketch: SublimeCms,
    pub dense: Dense,
    pub events: Vec<Event>,
    pub truth: BTreeMap<u64, u64>,
}

impl Trio {
    pub fn new(config: Config) -> Self {
        Self {
            sketch: SublimeCms::new(config).unwrap(),
            dense: Dense::new(shape(config)),
            events: Vec::new(),
            truth: BTreeMap::new(),
        }
    }

    pub fn count(&self, key: u64) -> u64 {
        self.truth.get(&key).copied().unwrap_or(0)
    }

    pub fn insert(&mut self, key: u64) {
        self.sketch.insert(key).unwrap();
        self.dense.insert(key);
        *self.truth.entry(key).or_default() += 1;
        self.settle(true, key);
    }

    /// Skips the operation when `key` is absent.
    pub fn remove(&mut self, key: u64) {
        let Some(count) = self.truth.get_mut(&key) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            self.truth.remove(&key);
        }
        self.sketch.remove_known(key).unwrap();
        self.dense.remove(key);
        self.settle(false, key);
    }

    fn settle(&mut self, add: bool, key: u64) {
        self.events.push((add, key, self.sketch.width()));
        if self.dense.total == 0 {
            self.events.clear();
        }
        assert_eq!(self.sketch.total(), self.dense.total);
        assert_eq!(self.sketch.width(), self.dense.width);
        let estimate = self.sketch.estimate(key);
        assert_eq!(estimate, self.dense.estimate(key));
        assert!(estimate >= self.count(key));
    }

    /// Compares every counter of every level with both models.
    pub fn check(&self) {
        self.sketch.validate().unwrap();
        let state = logical(&self.sketch);
        let kept: Vec<_> = self.dense.levels.iter().filter(|l| !l.is_empty()).collect();
        assert_eq!(state.levels.iter().collect::<Vec<_>>(), kept);
        let replayed = oracle::replay_cells(&self.events, self.dense.shape, self.dense.width);
        for (row, expected) in state.levels.last().unwrap().iter().zip(replayed) {
            assert!(row.iter().map(|&cell| i128::from(cell)).eq(expected));
        }
        for (&key, &count) in &self.truth {
            assert!(self.sketch.estimate(key) >= count);
        }
    }
}
