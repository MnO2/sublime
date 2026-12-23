//! Bit fields inside a 512-bit chunk. Bit 0 is the least significant bit of
//! the first word. No shift amount ever reaches 64.

/// Words per chunk.
pub(crate) const WORDS: usize = 8;

pub(crate) type Words = [u64; WORDS];

/// The `len` lowest bits, for `len <= 64`.
#[inline]
pub(crate) const fn low_mask(len: usize) -> u64 {
    if len >= 64 {
        u64::MAX
    } else {
        (1 << len) - 1
    }
}

/// Reads `len` bits starting at `at`, for `1 <= len <= 64`.
#[inline]
pub(crate) fn get(words: &Words, at: usize, len: usize) -> u64 {
    let (word, shift) = (at / 64, at % 64);
    let mut value = words[word] >> shift;
    if shift + len > 64 {
        value |= words[word + 1] << (64 - shift);
    }
    value & low_mask(len)
}

/// Overwrites `len` bits starting at `at` with the low bits of `value`.
#[inline]
pub(crate) fn put(words: &mut Words, at: usize, len: usize, value: u64) {
    let (word, shift) = (at / 64, at % 64);
    let mask = low_mask(len);
    let value = value & mask;
    words[word] = (words[word] & !(mask << shift)) | (value << shift);
    if shift + len > 64 {
        let taken = 64 - shift;
        words[word + 1] = (words[word + 1] & !(mask >> taken)) | (value >> taken);
    }
}

/// Adds one to the field starting at `at`, which must not be all ones.
#[inline]
pub(crate) fn increment(words: &mut Words, at: usize) {
    let word = at / 64;
    let (sum, carry) = words[word].overflowing_add(1 << (at % 64));
    words[word] = sum;
    if carry {
        // The field continues in the next word and has room there.
        words[word + 1] += 1;
    }
}

/// Subtracts one from the field starting at `at`, which must not be zero.
#[inline]
pub(crate) fn decrement(words: &mut Words, at: usize) {
    let word = at / 64;
    let (difference, borrow) = words[word].overflowing_sub(1 << (at % 64));
    words[word] = difference;
    if borrow {
        words[word + 1] -= 1;
    }
}

/// Moves everything from bit `at` on up by `len` bits, for `1 <= len < 64`,
/// and writes `value` into the gap. The top `len` bits are lost.
#[inline]
pub(crate) fn insert(words: &mut Words, at: usize, len: usize, value: u64) {
    let word = at / 64;
    for w in (word + 1..WORDS).rev() {
        words[w] = words[w] << len | words[w - 1] >> (64 - len);
    }
    let below = low_mask(at % 64);
    words[word] = (words[word] & below) | (words[word] & !below) << len;
    // Bits from below `at` that reached the next word are overwritten here.
    put(words, at, len, value);
}

/// Deletes `len` bits at `at`, for `1 <= len < 64`, moving the rest down.
/// Zeros enter at the top.
#[inline]
pub(crate) fn remove(words: &mut Words, at: usize, len: usize) {
    let word = at / 64;
    let below = low_mask(at % 64);
    let kept = words[word] & below;
    for w in word..WORDS {
        let next = if w + 1 < WORDS { words[w + 1] } else { 0 };
        words[w] = words[w] >> len | next << (64 - len);
    }
    words[word] = kept | (words[word] & !below);
}

#[inline]
pub(crate) fn test(words: &Words, at: usize) -> bool {
    words[at / 64] >> (at % 64) & 1 == 1
}

#[inline]
pub(crate) fn assign(words: &mut Words, at: usize, value: bool) {
    let bit = 1 << (at % 64);
    if value {
        words[at / 64] |= bit;
    } else {
        words[at / 64] &= !bit;
    }
}

/// Number of ones in `from..to`.
#[inline]
pub(crate) fn count(words: &Words, from: usize, to: usize) -> usize {
    if from >= to {
        return 0;
    }
    let (first, last) = (from / 64, (to - 1) / 64);
    let head = u64::MAX << (from % 64);
    let tail = low_mask((to - 1) % 64 + 1);
    if first == last {
        return (words[first] & head & tail).count_ones() as usize;
    }
    let inner: u32 = words[first + 1..last].iter().map(|w| w.count_ones()).sum();
    ((words[first] & head).count_ones() + inner + (words[last] & tail).count_ones()) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::oracle::Rng;
    use crate::testing::stride;

    fn bit(words: &Words, at: usize) -> bool {
        words[at / 64] & (1 << (at % 64)) != 0
    }

    #[test]
    fn fields_match_single_bits() {
        let mut rng = Rng::new(3);
        for len in (1..=64).step_by(stride(7)) {
            for at in (0..=512 - len).step_by(stride(61)) {
                let before: Words = std::array::from_fn(|_| rng.next());
                let value = rng.next();
                let mut after = before;
                put(&mut after, at, len, value);
                for i in 0..512 {
                    let expected = if (at..at + len).contains(&i) {
                        value >> (i - at) & 1 == 1
                    } else {
                        bit(&before, i)
                    };
                    assert_eq!(bit(&after, i), expected, "at {at} len {len} bit {i}");
                }
                assert_eq!(get(&after, at, len), value & low_mask(len));
            }
        }
    }

    #[test]
    fn shifts_match_a_bit_list() {
        let mut rng = Rng::new(21);
        let list = |words: &Words| (0..512).map(|i| bit(words, i)).collect::<Vec<_>>();
        for len in [1, 2, 3, 4, 31, 63] {
            for at in (0..=512 - len).step_by(stride(61)) {
                let words: Words = std::array::from_fn(|_| rng.next());
                let value = rng.next();
                let mut expected = list(&words);
                for i in 0..len {
                    expected.insert(at + i, value >> i & 1 == 1);
                }
                expected.truncate(512);
                let mut wider = words;
                insert(&mut wider, at, len, value);
                assert_eq!(list(&wider), expected, "insert at {at} len {len}");

                let mut expected = list(&words);
                expected.drain(at..at + len);
                expected.resize(512, false);
                let mut narrower = words;
                remove(&mut narrower, at, len);
                assert_eq!(list(&narrower), expected, "remove at {at} len {len}");
            }
        }
    }

    #[test]
    fn unit_steps_stay_inside_the_field() {
        let mut rng = Rng::new(8);
        for len in (1..=63).step_by(stride(7)) {
            for at in (0..=512 - len).step_by(stride(61)) {
                let before: Words = std::array::from_fn(|_| rng.next());
                let top = low_mask(len);
                for value in [0, 1, top / 2, top / 2 + 1, top - 1, top, rng.next() & top] {
                    let mut start = before;
                    put(&mut start, at, len, value);
                    if value < top {
                        let (mut stepped, mut expected) = (start, start);
                        increment(&mut stepped, at);
                        put(&mut expected, at, len, value + 1);
                        assert_eq!(stepped, expected);
                    }
                    if value > 0 {
                        let (mut stepped, mut expected) = (start, start);
                        decrement(&mut stepped, at);
                        put(&mut expected, at, len, value - 1);
                        assert_eq!(stepped, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn single_bits_and_counts_match_a_scan() {
        let mut rng = Rng::new(4);
        for round in (0..40).step_by(stride(20)) {
            let mut words: Words = std::array::from_fn(|_| rng.next() & rng.next());
            if round == 0 {
                words = [u64::MAX; WORDS];
            }
            for from in (0..=512).step_by(if round < 4 { stride(43) } else { 7 * stride(9) }) {
                let mut ones = 0;
                assert_eq!(count(&words, from, from), 0);
                for to in from + 1..=512 {
                    ones += usize::from(bit(&words, to - 1));
                    assert_eq!(count(&words, from, to), ones);
                }
            }
            for at in (0..512).step_by(stride(43)) {
                assert_eq!(test(&words, at), bit(&words, at));
                for value in [true, false] {
                    let mut changed = words;
                    assign(&mut changed, at, value);
                    for i in 0..512 {
                        let expected = if i == at { value } else { bit(&words, i) };
                        assert_eq!(bit(&changed, i), expected);
                    }
                }
            }
        }
    }
}
