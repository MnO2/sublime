//! Stable mapping from keys to one counter per row.

use crate::config::MAX_DEPTH;

const STREAM: u64 = 0x9e37_79b9_7f4a_7c15;

/// SplitMix64 finalizer over a per-row offset. All arithmetic is modulo 2^64.
#[inline]
pub(crate) fn hash(key: u64, seed: u64, row: usize) -> u64 {
    let mut z = key
        .wrapping_add(seed)
        .wrapping_add((row as u64 + 1).wrapping_mul(STREAM));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Low bits of the hash. Truncation happens before the cast so that 32-bit
/// targets agree with 64-bit ones.
#[inline]
pub(crate) fn slot(key: u64, seed: u64, row: usize, width: usize) -> usize {
    (hash(key, seed, row) & (width as u64 - 1)) as usize
}

/// The counters touched by one key, one per row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Slots {
    at: [usize; MAX_DEPTH],
    depth: usize,
}

impl Slots {
    #[inline]
    pub(crate) fn of(key: u64, seed: u64, width: usize, depth: usize) -> Self {
        let mut at = [0; MAX_DEPTH];
        for (row, entry) in at.iter_mut().enumerate().take(depth) {
            *entry = slot(key, seed, row, width);
        }
        Self { at, depth }
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[usize] {
        &self.at[..self.depth]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::stride;

    #[test]
    fn doubling_refines_every_address() {
        for key in (0..2000)
            .chain(u64::MAX - 50..=u64::MAX)
            .step_by(stride(97))
        {
            for row in [0, 1, 4, 31] {
                for shift in 4..(usize::BITS - 1).min(40) {
                    let width = 1_usize << shift;
                    assert_eq!(
                        slot(key, 7, row, 2 * width) % width,
                        slot(key, 7, row, width)
                    );
                }
            }
        }
    }

    #[test]
    fn reference_value_and_row_separation() {
        // First output of the published SplitMix64 generator for state 0.
        assert_eq!(hash(0, 0, 0), 0xe220_a839_7b1d_cdaf);
        let distinct: std::collections::HashSet<_> = (0..32).map(|r| hash(9, 7, r)).collect();
        assert_eq!(distinct.len(), 32);
    }
}
