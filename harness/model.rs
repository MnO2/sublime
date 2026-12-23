// Test-only dense specification. Never import in the product.
#![allow(dead_code)]
pub fn slot(key: u64, seed: u64, r: usize, w: usize) -> usize {
    let mut z = key
        .wrapping_add(seed)
        .wrapping_add((r as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) as usize) % w
}
#[derive(Clone)]
pub struct Dense {
    pub n: u64,
    pub w: usize,
    pub rows: usize,
    pub seed: u64,
    pub limit: u128,
    pub data: Vec<u64>,
    pub history: Vec<Vec<u64>>,
}
impl Dense {
    pub fn new() -> Self {
        Self {
            n: 0,
            w: 16,
            rows: 3,
            seed: 7,
            limit: 64,
            data: vec![0; 48],
            history: vec![],
        }
    }
    pub fn estimate(&self, x: u64) -> u64 {
        (0..self.rows)
            .map(|r| self.data[r * self.w + slot(x, self.seed, r, self.w)])
            .min()
            .unwrap()
    }
    pub fn step(&mut self, x: u64, add: bool) {
        if add && u128::from(self.n) == self.limit {
            let mut next = Vec::new();
            for row in self.data.chunks_exact(self.w) {
                next.extend_from_slice(row);
                next.extend_from_slice(row);
            }
            self.history.push(std::mem::replace(&mut self.data, next));
            self.w *= 2;
            self.limit *= 4;
        }
        for r in 0..self.rows {
            let i = r * self.w + slot(x, self.seed, r, self.w);
            self.data[i] = if add {
                self.data[i] + 1
            } else {
                self.data[i].checked_sub(1).unwrap()
            };
        }
        if add {
            self.n += 1;
        } else {
            self.n -= 1;
        }
        if self.n == 0 {
            *self = Self::new();
            return;
        }
        if !add && !self.history.is_empty() {
            let hi = self.limit / 4;
            let lo = if self.history.len() == 1 { 0 } else { hi / 4 };
            if u128::from(self.n) < (hi + lo) / 2 {
                let mut old = self.history.pop().unwrap();
                self.w /= 2;
                for (row, base) in self
                    .data
                    .chunks_exact(2 * self.w)
                    .zip(old.chunks_exact_mut(self.w))
                {
                    for j in 0..self.w {
                        let value =
                            i128::from(row[j]) + i128::from(row[j + self.w]) - i128::from(base[j]);
                        base[j] = u64::try_from(value).unwrap();
                    }
                }
                self.limit = hi;
                self.data = old;
            }
        }
    }
}
pub fn stream() -> Vec<(bool, u64)> {
    let mut ops = vec![];
    for i in 0..4097u64 {
        let x = if i % 4 == 0 {
            0
        } else {
            (i * 37 + i / 7) % 128
        };
        ops.push((true, x));
    }
    let mut pending: Vec<_> = ops.iter().map(|p| p.1).collect();
    while !pending.is_empty() {
        let j = (pending.len() * 31 + 17) % pending.len();
        ops.push((false, pending.swap_remove(j)));
    }
    ops
}
// Alternative explanation by signed event footprints. An event reaches every
// descendant of its coarsest address since the event. No parent subtraction.
pub fn journal_cells(events: &[(bool, u64, usize)], width: usize) -> Vec<i64> {
    let mut cells = vec![0; 3 * width];
    let mut footprint = width;
    for &(add, x, w) in events.iter().rev() {
        footprint = footprint.min(w);
        for r in 0..3 {
            for j in (slot(x, 7, r, footprint)..width).step_by(footprint) {
                cells[r * width + j] += if add { 1 } else { -1 };
            }
        }
    }
    cells
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projections_match_history() {
        let mut m = Dense::new();
        let mut f = [0u64; 128];
        let mut history = vec![];
        let mut grows = 0;
        let mut shrinks = 0;
        for (i, (add, x)) in stream().into_iter().enumerate() {
            let before = m.w;
            m.step(x, add);
            let cnt = &mut f[x as usize];
            if add {
                *cnt += 1;
            } else {
                *cnt -= 1;
            }
            // Delete is applied before contraction. Mark the smaller width for all prior events.
            history.push((add, x, m.w));
            if m.n == 0 {
                history.clear();
            }
            grows += usize::from(m.w > before);
            shrinks += usize::from(m.w < before);
            if i % 127 == 0 || before != m.w || m.n == 0 {
                let cells = journal_cells(&history, m.w);
                for (j, &v) in cells.iter().enumerate() {
                    assert_eq!(v, i64::try_from(m.data[j]).unwrap());
                }
                for (k, &v) in f.iter().enumerate() {
                    assert!(m.estimate(k as u64) >= v);
                }
            }
        }
        assert_eq!((grows, shrinks), (4, 4));
        assert_eq!(m.n, 0);
    }
    #[test]
    fn prefix_consistency() {
        for k in 0..4096 {
            for r in 0..3 {
                for w in [16, 32, 64, 128, 256] {
                    assert_eq!(slot(k, 7, r, 2 * w) % w, slot(k, 7, r, w));
                }
            }
        }
    }
    #[test]
    fn trit_example() {
        assert_eq!(slot(0, 7, 0, 16), 7);
        let mut high = 5u64;
        let mut tags = vec![];
        while high > 0 {
            tags.push([0, 2, 1][(high % 3) as usize]);
            high /= 3;
        }
        tags.push(3);
        assert_eq!(tags, [1, 2, 3]);
    }
}

#[test]
fn regrow_after_partial_delete() {
    let mut m = Dense::new();
    let mut f = [0_u64; 37];
    let mut log = Vec::new();
    for (phase, target) in [257, 159, 302, 31, 65, 32, 85, 1].into_iter().enumerate() {
        while m.n != target {
            let add = m.n < target;
            let mut x = (m.n as usize * 23 + phase) % 37;
            while !add && f[x] == 0 {
                x = (x + 1) % 37;
            }
            if add {
                f[x] += 1
            } else {
                f[x] -= 1
            }
            m.step(x as u64, add);
            log.push((add, x as u64, m.w));
            for (k, &n) in f.iter().enumerate() {
                assert!(m.estimate(k as u64) >= n);
            }
        }
        let v = journal_cells(&log, m.w);
        for (&a, &b) in m.data.iter().zip(v.iter()) {
            assert_eq!(a as i64, b);
        }
    }
}
