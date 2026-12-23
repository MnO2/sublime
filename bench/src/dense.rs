//! Plain Count-Min Sketches to compare with. Same key mapping as the product.

use sublime::{Error, Growth};

#[inline]
fn hash(key: u64, seed: u64, row: usize) -> u64 {
    let mut z = key
        .wrapping_add(seed)
        .wrapping_add((row as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// Fixed width, `u32` or `u64` counters. Stops at an overflow instead of
/// saturating.
pub struct Dense<T> {
    cells: Vec<T>,
    width: usize,
    depth: usize,
    seed: u64,
}

macro_rules! dense {
    ($t:ty) => {
        impl Dense<$t> {
            pub fn new(width: usize, depth: usize, seed: u64) -> Self {
                Self {
                    cells: vec![0; width * depth],
                    width,
                    depth,
                    seed,
                }
            }

            /// Widths need not be powers of two, so that byte budgets can be
            /// met exactly.
            #[inline]
            fn at(&self, key: u64, row: usize) -> usize {
                let h = hash(key, self.seed, row);
                let slot = if self.width.is_power_of_two() {
                    h & (self.width as u64 - 1)
                } else {
                    h % self.width as u64
                };
                row * self.width + slot as usize
            }

            #[inline]
            pub fn insert(&mut self, key: u64) -> Result<(), Error> {
                for row in 0..self.depth {
                    let at = self.at(key, row);
                    let next = self.cells[at].checked_add(1);
                    self.cells[at] = next.ok_or(Error::CountOverflow)?;
                }
                Ok(())
            }

            #[inline]
            pub fn remove(&mut self, key: u64) -> Result<(), Error> {
                for row in 0..self.depth {
                    let at = self.at(key, row);
                    let next = self.cells[at].checked_sub(1);
                    self.cells[at] = next.ok_or(Error::Underflow)?;
                }
                Ok(())
            }

            #[inline]
            pub fn estimate(&self, key: u64) -> u64 {
                let cells = (0..self.depth).map(|row| self.cells[self.at(key, row)]);
                u64::from(cells.min().unwrap_or(0))
            }

            pub fn bytes(&self) -> usize {
                std::mem::size_of_val(&self.cells[..])
            }
        }
    };
}
dense!(u32);
dense!(u64);

/// Plain `u64` counters that widen exactly when the product does, keeping
/// frozen levels for deletions.
pub struct Scheduled {
    live: Dense<u64>,
    frozen: Vec<Vec<u64>>,
    growth: Growth,
    total: u64,
    grow_above: u128,
    contract_below: u128,
}

impl Scheduled {
    pub fn new(width: usize, depth: usize, seed: u64, growth: Growth) -> Self {
        let mut new = Self {
            live: Dense::<u64>::new(width, depth, seed),
            frozen: Vec::new(),
            growth,
            total: 0,
            grow_above: 0,
            contract_below: 0,
        };
        new.set_thresholds();
        new
    }

    fn set_thresholds(&mut self) {
        let level = self.frozen.len() as u32;
        let top = |level: u32| match self.growth {
            Growth::Fixed => 1 << 64,
            Growth::Sqrt { first } => u128::from(first) << (2 * level),
            Growth::Linear { first } => u128::from(first) << level,
        };
        self.grow_above = top(level);
        self.contract_below = match level {
            0 => 0,
            1 => top(0) / 2,
            _ => (top(level - 1) + top(level - 2)) / 2,
        };
    }

    #[inline]
    pub fn insert(&mut self, key: u64) -> Result<(), Error> {
        self.total += 1;
        if u128::from(self.total) > self.grow_above {
            let rows = self.live.cells.chunks(self.live.width);
            let wide = rows.flat_map(|row| [row, row]).flatten().copied().collect();
            self.frozen
                .push(std::mem::replace(&mut self.live.cells, wide));
            self.live.width *= 2;
            self.set_thresholds();
        }
        self.live.insert(key)
    }

    #[inline]
    pub fn remove(&mut self, key: u64) -> Result<(), Error> {
        self.live.remove(key)?;
        self.total -= 1;
        if u128::from(self.total) < self.contract_below {
            let mut parent = self.frozen.pop().ok_or(Error::Invariant)?;
            let half = self.live.width / 2;
            let rows = self.live.cells.chunks(self.live.width);
            for (parent, wide) in parent.chunks_mut(half).zip(rows) {
                for (i, cell) in parent.iter_mut().enumerate() {
                    *cell = wide[i] + wide[i + half] - *cell;
                }
            }
            self.live.cells = parent;
            self.live.width = half;
            self.set_thresholds();
        }
        Ok(())
    }

    #[inline]
    pub fn estimate(&self, key: u64) -> u64 {
        self.live.estimate(key)
    }

    pub fn bytes(&self) -> usize {
        self.live.bytes() + self.frozen.iter().map(|f| 8 * f.len()).sum::<usize>()
    }
}
