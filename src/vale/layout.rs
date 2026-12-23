//! Geometry of a chunk.
//!
//! | bits | content |
//! |---|---|
//! | `0..c*s` | stubs: the low `s` bits of each of the `c` counters |
//! | `c*s..c*(s+1)` | overflow bitmap: whether the high part is non-zero |
//! | `pool..pool+2*fragments` | ternary extensions, or a 32-bit tail index |
//! | `511` | mode: 0 inline, 1 tails |

use super::bits::{self, low_mask, Words, WORDS};
use crate::Error;
use std::mem::{align_of, size_of};

pub(crate) const MAX_COUNTERS: usize = 96;
const MAX_FIXED_BITS: usize = 448;
const MODE_BIT: usize = 511;
/// Width of the tail index stored at the start of the pool.
const INDEX_BITS: usize = 32;

/// The low bit of every 2-bit fragment.
const FRAGMENT_LOW: u64 = 0x5555_5555_5555_5555;

/// The unit of storage and of rebuilding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(align(64))]
pub(crate) struct Chunk(pub(crate) Words);

const _: () = assert!(size_of::<Chunk>() == 64 && align_of::<Chunk>() == 64);

impl Chunk {
    pub(crate) const EMPTY: Self = Self([0; WORDS]);

    #[inline]
    pub(crate) fn has_tail(&self) -> bool {
        self.0[WORDS - 1] >> 63 == 1
    }
}

/// How many counters share a chunk and how many low bits each keeps in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    counters: usize,
    stub_bits: usize,
    pool: usize,
    fragments: usize,
}

impl Layout {
    pub(crate) const DEFAULT: Self = Self::derive(64, 5);

    const fn derive(counters: usize, stub_bits: usize) -> Self {
        let fixed = counters * (stub_bits + 1);
        let pool = fixed + fixed % 2;
        Self {
            counters,
            stub_bits,
            pool,
            fragments: (MODE_BIT - pool) / 2,
        }
    }

    pub(crate) fn new(counters: usize, stub_bits: usize) -> Result<Self, Error> {
        let in_range = (1..=MAX_COUNTERS).contains(&counters) && (1..=63).contains(&stub_bits);
        if in_range && counters * (stub_bits + 1) <= MAX_FIXED_BITS {
            Ok(Self::derive(counters, stub_bits))
        } else {
            Err(Error::Invariant)
        }
    }

    /// Largest number of counters per chunk for a stub length.
    pub(crate) fn max_counters(stub_bits: usize) -> usize {
        (MAX_FIXED_BITS / (stub_bits + 1)).min(MAX_COUNTERS)
    }

    #[inline]
    pub(crate) fn counters(&self) -> usize {
        self.counters
    }

    #[inline]
    pub(crate) fn stub_bits(&self) -> usize {
        self.stub_bits
    }

    /// Capacity of the extension pool in 2-bit fragments.
    #[inline]
    pub(crate) fn fragments(&self) -> usize {
        self.fragments
    }

    #[inline]
    pub(crate) fn stub_max(&self) -> u64 {
        low_mask(self.stub_bits)
    }

    #[inline]
    pub(crate) fn stub_at(&self, local: usize) -> usize {
        local * self.stub_bits
    }

    #[inline]
    pub(crate) fn overflow_at(&self, local: usize) -> usize {
        self.counters * self.stub_bits + local
    }

    #[inline]
    pub(crate) fn fragment_at(&self, fragment: usize) -> usize {
        self.pool + 2 * fragment
    }

    #[inline]
    pub(crate) fn stub(&self, words: &Words, local: usize) -> u64 {
        bits::get(words, self.stub_at(local), self.stub_bits)
    }

    #[inline]
    pub(crate) fn overflows(&self, words: &Words, local: usize) -> bool {
        bits::test(words, self.overflow_at(local))
    }

    /// Number of extensions stored before that of `local`.
    #[inline]
    pub(crate) fn rank(&self, words: &Words, local: usize) -> usize {
        bits::count(words, self.overflow_at(0), self.overflow_at(local))
    }

    /// The delimiters of word `word`, marked at their low bits.
    #[inline]
    fn delimiters(&self, words: &Words, word: usize) -> u64 {
        let mut found = words[word] & (words[word] >> 1) & FRAGMENT_LOW;
        if word == self.pool / 64 {
            found &= u64::MAX << (self.pool % 64);
        }
        if word == WORDS - 1 {
            // Bit 510 is never part of a fragment and bit 511 is the mode.
            found &= low_mask(62);
        }
        found
    }

    /// Position of the `index`-th delimiter, counting fragments and
    /// delimiters from zero.
    #[inline]
    pub(crate) fn select(&self, words: &Words, index: usize) -> Option<usize> {
        let mut left = index;
        for word in self.pool / 64..WORDS {
            let mut found = self.delimiters(words, word);
            let here = found.count_ones() as usize;
            if left < here {
                for _ in 0..left {
                    found &= found - 1;
                }
                let at = word * 64 + found.trailing_zeros() as usize;
                return Some((at - self.pool) / 2);
            }
            left -= here;
        }
        None
    }

    /// The fragments `start..end` holding the digits of extension `rank`.
    #[inline]
    pub(crate) fn segment(&self, words: &Words, rank: usize) -> Option<(usize, usize)> {
        let position =
            |word: usize, found: u64| (word * 64 + found.trailing_zeros() as usize - self.pool) / 2;
        let mut word = self.pool / 64;
        let mut found = self.delimiters(words, word);
        let mut start = 0;
        if rank > 0 {
            // Find the previous delimiter, then continue behind it.
            let mut left = rank - 1;
            loop {
                let here = found.count_ones() as usize;
                if left < here {
                    break;
                }
                left -= here;
                word += 1;
                if word == WORDS {
                    return None;
                }
                found = self.delimiters(words, word);
            }
            for _ in 0..left {
                found &= found - 1;
            }
            start = position(word, found) + 1;
            found &= found - 1;
        }
        while found == 0 {
            word += 1;
            if word == WORDS {
                return None;
            }
            found = self.delimiters(words, word);
        }
        Some((start, position(word, found)))
    }

    /// Number of fragments up to the last non-zero one of an inline chunk,
    /// which is the last delimiter.
    #[inline]
    pub(crate) fn used(&self, words: &Words) -> usize {
        for word in (self.pool / 64..WORDS).rev() {
            let mut bits = words[word];
            if word == self.pool / 64 {
                bits &= u64::MAX << (self.pool % 64);
            }
            if bits != 0 {
                return (word * 64 + 63 - bits.leading_zeros() as usize - self.pool) / 2 + 1;
            }
        }
        0
    }

    pub(crate) fn tail_index(&self, chunk: &Chunk) -> u32 {
        bits::get(&chunk.0, self.pool, INDEX_BITS) as u32
    }

    /// Replaces the pool by a reference to an external tail.
    pub(crate) fn set_tail(&self, chunk: &mut Chunk, index: u32) {
        self.clear_pool(chunk);
        bits::put(&mut chunk.0, self.pool, INDEX_BITS, u64::from(index));
        bits::assign(&mut chunk.0, MODE_BIT, true);
    }

    /// Zeroes everything after the bitmap, the mode included.
    pub(crate) fn clear_pool(&self, chunk: &mut Chunk) {
        let from = self.overflow_at(self.counters);
        let (word, shift) = (from / 64, from % 64);
        chunk.0[word] &= low_mask(shift);
        chunk.0[word + 1..].fill(0);
    }

    /// Whether every bit outside the fields described above is zero. For tail
    /// chunks the pool may only contain the index.
    pub(crate) fn is_padded(&self, chunk: &Chunk) -> bool {
        let words = &chunk.0;
        let used_end = if chunk.has_tail() {
            self.pool + INDEX_BITS
        } else {
            self.fragment_at(self.fragments)
        };
        bits::count(words, self.overflow_at(self.counters), self.pool) == 0
            && bits::count(words, used_end, MODE_BIT) == 0
    }
}

#[cfg(test)]
pub(crate) fn every_layout() -> impl Iterator<Item = Layout> {
    (1..=63)
        .flat_map(|stub_bits| {
            (1..=Layout::max_counters(stub_bits)).map(move |c| Layout::new(c, stub_bits).unwrap())
        })
        .step_by(crate::testing::stride(211))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_are_disjoint_and_ordered() {
        let mut layouts = 0;
        for l in every_layout() {
            layouts += 1;
            assert_eq!(l.overflow_at(0), l.stub_at(l.counters));
            let bitmap_end = l.overflow_at(l.counters);
            assert!(l.pool >= bitmap_end && l.pool - bitmap_end <= 1 && l.pool % 2 == 0);
            assert_eq!(l.fragment_at(l.fragments), MODE_BIT - 1);
            assert!(l.pool + INDEX_BITS < MODE_BIT);
            assert!(l.fragments >= 31);
        }
        assert_eq!(layouts, 1452_usize.div_ceil(crate::testing::stride(211)));
        let d = Layout::DEFAULT;
        assert_eq!(
            (d.counters, d.stub_bits, d.pool, d.fragments),
            (64, 5, 384, 63)
        );
    }

    #[test]
    fn rejects_shapes_outside_the_limits() {
        for (c, s) in [
            (0, 5),
            (97, 1),
            (64, 0),
            (64, 64),
            (7, 64),
            (64, 7),
            (8, 63),
            (usize::MAX, 63),
        ] {
            assert!(Layout::new(c, s).is_err(), "{c} {s}");
        }
        for s in 1..=63 {
            let c = Layout::max_counters(s);
            assert!(Layout::new(c, s).is_ok() && Layout::new(c + 1, s).is_err());
        }
    }

    #[test]
    fn tail_references_replace_the_pool_only() {
        for l in every_layout() {
            let mut chunk = Chunk([u64::MAX; WORDS]);
            l.set_tail(&mut chunk, 0xdead_beef);
            assert!(chunk.has_tail() && l.is_padded(&chunk));
            assert_eq!(l.tail_index(&chunk), 0xdead_beef);
            let fixed = l.overflow_at(l.counters);
            assert_eq!(bits::count(&chunk.0, 0, fixed), fixed);
            assert_eq!(
                bits::count(&chunk.0, fixed, 512),
                0xdead_beef_u32.count_ones() as usize + 1
            );
            l.clear_pool(&mut chunk);
            assert_eq!(bits::count(&chunk.0, 0, 512), fixed);
        }
    }
}
