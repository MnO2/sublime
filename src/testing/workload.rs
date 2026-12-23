//! Deterministic streams for the measurements in `bench/`.
#![allow(dead_code)]

use super::oracle::{slot, top, Policy, Rng};

/// Marks a deletion. The other bits are the index of the key.
pub const DELETE: u64 = 1 << 63;

/// Updates over the keys `0..distinct`, or over `names` when present.
pub struct Stream {
    pub ops: Vec<u64>,
    pub distinct: usize,
    pub names: Option<Vec<u64>>,
}

impl Stream {
    pub fn key(&self, index: u64) -> u64 {
        self.names.as_ref().map_or(index, |n| n[index as usize])
    }

    /// Updates with key indices replaced by keys.
    pub fn resolved(&self) -> impl Iterator<Item = (bool, u64)> + '_ {
        let ops = self.ops.iter();
        ops.map(|&op| (op & DELETE == 0, self.key(op & !DELETE)))
    }

    pub fn has_deletions(&self) -> bool {
        self.ops.iter().any(|op| op & DELETE != 0)
    }

    /// Remaining count of every key.
    pub fn truth(&self) -> Vec<u32> {
        let mut counts = vec![0_u32; self.distinct];
        for op in &self.ops {
            let count = &mut counts[(op & !DELETE) as usize];
            *count = if op & DELETE == 0 {
                *count + 1
            } else {
                count.checked_sub(1).expect("legal stream")
            };
        }
        counts
    }
}

/// Walker's alias method: constant time per sample.
pub struct Zipf {
    keep: Vec<u64>,
    alias: Vec<u32>,
}

impl Zipf {
    /// Rank `r` (from 1) has weight `r^-exponent`.
    pub fn new(universe: usize, exponent: f64) -> Self {
        let weights: Vec<f64> = (1..=universe)
            .map(|rank| (rank as f64).powf(-exponent))
            .collect();
        let scale = universe as f64 / weights.iter().sum::<f64>();
        let mut share: Vec<f64> = weights.iter().map(|weight| weight * scale).collect();
        let (mut small, mut large): (Vec<usize>, Vec<usize>) =
            (0..universe).partition(|&i| share[i] < 1.0);
        let mut alias: Vec<u32> = (0..universe as u32).collect();
        while let (Some(&little), Some(&big)) = (small.last(), large.last()) {
            small.pop();
            alias[little] = big as u32;
            share[big] -= 1.0 - share[little];
            if share[big] < 1.0 {
                large.pop();
                small.push(big);
            }
        }
        for i in small.into_iter().chain(large) {
            share[i] = 1.0;
        }
        let keep = share.iter().map(|&s| (s * 2_f64.powi(64)) as u64).collect();
        Self { keep, alias }
    }

    pub fn sample(&self, rng: &mut Rng) -> u64 {
        let i = rng.below(self.keep.len() as u64) as usize;
        if rng.next() <= self.keep[i] {
            i as u64
        } else {
            u64::from(self.alias[i])
        }
    }
}

pub const UNIVERSE: usize = 100_000;

pub const NAMES: [&str; 15] = [
    "zipf0.0",
    "zipf0.8",
    "zipf1.2",
    "zipf1.6",
    "zipf2.4",
    "zipf3.2",
    "same",
    "unique",
    "rotate",
    "phases",
    "clustered",
    "fifo",
    "random-delete",
    "regrow",
    "oscillate",
];

/// `n` updates of the named workload. `seed` is also the sketch's seed, which
/// `clustered` needs. `oscillate` needs the growth policy.
pub fn stream(name: &str, n: usize, seed: u64, policy: Policy) -> Stream {
    let mut rng = Rng::new(seed ^ 0xbe_7c4);
    let mut distinct = UNIVERSE;
    let mut names = None;
    let zipf = |exponent: f64| Zipf::new(UNIVERSE, exponent);
    let ops = match name {
        "same" => {
            distinct = 1;
            vec![0; n]
        }
        "unique" => {
            distinct = n;
            (0..n as u64).collect()
        }
        // Nine of ten updates hit 64 keys that change every 100,000 updates.
        "rotate" => (0..n as u64)
            .map(|i| match rng.below(10) {
                0 => rng.below(UNIVERSE as u64),
                _ => (i / 100_000 * 64 + rng.below(64)) % UNIVERSE as u64,
            })
            .collect(),
        // Nine of ten updates hit one key, except in the middle third.
        "phases" => (0..n)
            .map(|i| match rng.below(10) {
                1.. if i * 3 / n != 1 => 0,
                _ => rng.below(UNIVERSE as u64),
            })
            .collect(),
        // 64 keys that stay in the first 64 counters of row 0 up to 2^20.
        "clustered" => {
            distinct = 64;
            let near = (0..).filter(|&key| slot(key, seed, 0, 1 << 20) < 64);
            names = Some(near.take(64).collect());
            (0..n).map(|_| rng.below(64)).collect()
        }
        // A sliding window of a tenth of the stream.
        "fifo" => {
            let zipf = zipf(1.0);
            let window = (n / 10).max(1);
            let mut ops: Vec<u64> = Vec::with_capacity(n);
            let mut arrivals = Vec::with_capacity(n);
            let mut expired = 0;
            while ops.len() < n {
                let key = zipf.sample(&mut rng);
                ops.push(key);
                arrivals.push(key);
                if arrivals.len() - expired > window && ops.len() < n {
                    ops.push(arrivals[expired] | DELETE);
                    expired += 1;
                }
            }
            ops
        }
        "random-delete" => {
            let zipf = zipf(1.0);
            let mut present = Vec::new();
            (0..n)
                .map(|_| {
                    if present.is_empty() || rng.below(10) < 6 {
                        let key = zipf.sample(&mut rng);
                        present.push(key);
                        key
                    } else {
                        let at = rng.below(present.len() as u64) as usize;
                        present.swap_remove(at) | DELETE
                    }
                })
                .collect()
        }
        // Grow, delete at random down to a tenth, fill up again.
        "regrow" => {
            let zipf = zipf(1.0);
            let peak = n * 10 / 28;
            let mut present = Vec::new();
            let mut ops = Vec::with_capacity(n);
            for _ in 0..peak {
                present.push(zipf.sample(&mut rng));
            }
            ops.extend_from_slice(&present);
            while present.len() > peak / 10 {
                let at = rng.below(present.len() as u64) as usize;
                ops.push(present.swap_remove(at) | DELETE);
            }
            while ops.len() < n {
                ops.push(zipf.sample(&mut rng));
            }
            ops
        }
        // Back and forth across one expansion and its contraction.
        "oscillate" => {
            let zipf = zipf(1.0);
            let levels = (0..64).take_while(|&j| top(policy, j) <= n as u128 / 4);
            let (high, low) = match levels.last() {
                Some(j) => {
                    let before = if j > 0 { top(policy, j - 1) } else { 0 };
                    let high = top(policy, j) as usize;
                    (high + 1, (high + before as usize) / 2 - 1)
                }
                None => (n / 4, n / 5),
            };
            let mut present = Vec::new();
            let mut ops = Vec::with_capacity(n);
            let mut up = true;
            while ops.len() < n {
                if up {
                    let key = zipf.sample(&mut rng);
                    present.push(key);
                    ops.push(key);
                    up = present.len() < high;
                } else {
                    let at = rng.below(present.len() as u64) as usize;
                    ops.push(present.swap_remove(at) | DELETE);
                    up = present.len() <= low;
                }
            }
            ops
        }
        _ => {
            let exponent = name.strip_prefix("zipf").and_then(|e| e.parse().ok());
            let zipf = zipf(exponent.unwrap_or_else(|| panic!("no workload {name}")));
            (0..n).map(|_| zipf.sample(&mut rng)).collect()
        }
    };
    Stream {
        ops,
        distinct,
        names,
    }
}

#[test]
#[cfg_attr(miri, ignore = "draws a million samples and only tests the generator")]
fn streams_are_legal_and_have_the_right_shape() {
    for policy in [None, Some((256, 4)), Some((64, 2))] {
        for name in NAMES {
            let s = stream(name, 20_000, 5, policy);
            assert_eq!(s.ops.len(), 20_000, "{name}");
            let kept: u64 = s.truth().iter().map(|&c| u64::from(c)).sum();
            assert!(kept > 0 && (kept < 20_000) == s.has_deletions(), "{name}");
        }
    }
    // Zipf frequencies: rank 1 is 2^1.2 times as frequent as rank 2.
    let zipf = Zipf::new(1000, 1.2);
    let mut rng = Rng::new(1);
    let mut seen = vec![0_u32; 1000];
    for _ in 0..1_000_000 {
        seen[zipf.sample(&mut rng) as usize] += 1;
    }
    let total: f64 = (1..=1000).map(|r| f64::from(r).powf(-1.2)).sum();
    for rank in [1, 2, 10, 100] {
        let expected = 1e6 * f64::from(rank).powf(-1.2) / total;
        let got = f64::from(seen[rank as usize - 1]);
        assert!((got - expected).abs() < 6.0 * expected.sqrt(), "{rank}");
    }
}
