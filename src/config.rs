use crate::Error;

/// How the width of every row reacts to the number of retained items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Growth {
    /// The width never changes.
    Fixed,
    /// Level `j` holds up to `first * 4^j` items, so the width follows the
    /// square root of the stream length.
    Sqrt {
        /// Number of items held before the first expansion.
        first: u64,
    },
    /// Level `j` holds up to `first * 2^j` items, so the width follows the
    /// stream length.
    Linear {
        /// Number of items held before the first expansion.
        first: u64,
    },
}

/// Which updates are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only insertions. Superseded levels are dropped on expansion.
    InsertOnly,
    /// Insertions, and deletions of keys the caller knows to be present.
    /// Superseded levels are kept so that the table can contract exactly.
    Turnstile,
}

/// Parameters fixed at construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// Initial number of counters per row. A power of two, at least 16.
    pub width: usize,
    /// Number of rows, between 1 and 32.
    pub depth: usize,
    /// Seed of the key mapping. Equal seeds give equal estimates.
    ///
    /// The seed is added to the key before mixing. With seed `s + 1` a key
    /// therefore uses the counters that `key + 1` uses with seed `s`, and
    /// tables of nearby keys make nearly the same errors. Pick random seeds,
    /// not consecutive ones, for sketches whose errors should be unrelated.
    pub seed: u64,
    /// Expansion policy.
    pub growth: Growth,
    /// Permitted updates.
    pub mode: Mode,
}

pub(crate) const MAX_DEPTH: usize = 32;
const MIN_WIDTH: usize = 16;

impl Default for Config {
    fn default() -> Self {
        Self {
            width: 64,
            depth: 3,
            seed: 7,
            growth: Growth::Sqrt { first: 4096 },
            mode: Mode::InsertOnly,
        }
    }
}

impl Config {
    pub(crate) fn check(&self) -> Result<(), Error> {
        let first_ok = match self.growth {
            Growth::Fixed => true,
            Growth::Sqrt { first } | Growth::Linear { first } => first >= 2,
        };
        let shape_ok = self.width >= MIN_WIDTH
            && self.width.is_power_of_two()
            && (1..=MAX_DEPTH).contains(&self.depth);
        if first_ok && shape_ok {
            Ok(())
        } else {
            Err(Error::InvalidConfig)
        }
    }
}
