//! Reference models for tests and benchmarks. They share no code with the
//! product: geometry is recomputed from the item count, never cached.
#![allow(dead_code)]

/// `(first, factor)`: level `j` holds up to `first * factor^j` items.
pub type Policy = Option<(u64, u64)>;

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub width: usize,
    pub depth: usize,
    pub seed: u64,
    pub policy: Policy,
    /// Keep frozen levels. Required for deletions.
    pub keep: bool,
}

pub fn slot(key: u64, seed: u64, row: usize, width: usize) -> usize {
    let mut z = key
        .wrapping_add(seed)
        .wrapping_add((row as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) % width as u64) as usize
}

/// Largest item count of level `j`, by repeated multiplication.
pub fn top(policy: Policy, j: usize) -> u128 {
    let Some((first, factor)) = policy else {
        return 1 << 64;
    };
    let mut t = u128::from(first);
    for _ in 0..j {
        t = (t * u128::from(factor)).min(1 << 64);
    }
    t
}

/// Plain counters plus one frozen copy per expansion.
#[derive(Clone, Debug)]
pub struct Dense {
    pub shape: Shape,
    pub total: u64,
    pub width: usize,
    /// `levels[j]` is the frozen level `j`; the last entry is live. With
    /// `keep == false` superseded entries are emptied.
    pub levels: Vec<Vec<Vec<u64>>>,
}

impl Dense {
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            total: 0,
            width: shape.width,
            levels: vec![vec![vec![0; shape.width]; shape.depth]],
        }
    }

    pub fn live(&self) -> &[Vec<u64>] {
        self.levels.last().unwrap()
    }

    pub fn estimate(&self, key: u64) -> u64 {
        let rows = self.live().iter().enumerate();
        rows.map(|(r, row)| row[slot(key, self.shape.seed, r, self.width)])
            .min()
            .unwrap()
    }

    pub fn insert(&mut self, key: u64) {
        self.total += 1;
        if u128::from(self.total) > top(self.shape.policy, self.levels.len() - 1) {
            let next = self.live().iter().map(|row| row.repeat(2)).collect();
            if !self.shape.keep {
                self.levels.last_mut().unwrap().clear();
            }
            self.levels.push(next);
            self.width *= 2;
        }
        self.bump(key, 1);
    }

    pub fn remove(&mut self, key: u64) {
        assert!(self.shape.keep);
        self.bump(key, -1);
        self.total -= 1;
        if self.total == 0 {
            *self = Self::new(self.shape);
            return;
        }
        let j = self.levels.len() - 1;
        if j == 0 {
            return;
        }
        let upper = top(self.shape.policy, j - 1);
        let lower = if j > 1 {
            top(self.shape.policy, j - 2)
        } else {
            0
        };
        if u128::from(self.total) < (upper + lower) / 2 {
            let wide = self.levels.pop().unwrap();
            self.width /= 2;
            for (narrow, wide) in self.levels.last_mut().unwrap().iter_mut().zip(wide) {
                for (i, cell) in narrow.iter_mut().enumerate() {
                    let both = i128::from(wide[i]) + i128::from(wide[i + self.width]);
                    *cell = u64::try_from(both - i128::from(*cell)).expect("negative projection");
                }
            }
        }
    }

    fn bump(&mut self, key: u64, delta: i64) {
        let (seed, width) = (self.shape.seed, self.width);
        for (r, row) in self.levels.last_mut().unwrap().iter_mut().enumerate() {
            let cell = &mut row[slot(key, seed, r, width)];
            *cell = cell.checked_add_signed(delta).expect("counter range");
        }
    }
}

/// `(is_insertion, key, width when the event settled)`, oldest first.
pub type Event = (bool, u64, usize);

/// Rebuilds the live counters from the event log alone. Every event reaches
/// the cells congruent to its hash modulo the narrowest width seen since.
pub fn replay_cells(events: &[Event], shape: Shape, width: usize) -> Vec<Vec<i128>> {
    let mut cells = vec![vec![0_i128; width]; shape.depth];
    let mut narrowest = width;
    for &(add, key, settled) in events.iter().rev() {
        narrowest = narrowest.min(settled);
        for (r, row) in cells.iter_mut().enumerate() {
            let start = slot(key, shape.seed, r, narrowest);
            for cell in row[start..].iter_mut().step_by(narrowest) {
                *cell += if add { 1 } else { -1 };
            }
        }
    }
    cells
}

/// Small deterministic generator (xorshift64*), unrelated to the key mapping.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0xd134_2543_de82_ef95) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, bound: u64) -> u64 {
        ((u128::from(self.next()) * u128::from(bound)) >> 64) as u64
    }
}
