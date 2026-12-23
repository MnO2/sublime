//! Ternary extensions and whole-chunk packing.
//!
//! A counter `v` is split into `lo + (hi << s)`. A non-zero `hi` is written
//! in base 3, least significant digit first, one digit per 2-bit fragment,
//! followed by the delimiter `11`. Digits 0, 1, 2 are stored as 00, 10, 01.

use super::bits;
use super::layout::{Chunk, Layout, MAX_COUNTERS};
use crate::Error;

const DELIMITER: u64 = 3;
/// Digits needed for any `u64`.
const MAX_DIGITS: usize = 41;

const POWERS: [u64; MAX_DIGITS] = {
    let mut table = [1; MAX_DIGITS];
    let mut i = 1;
    while i < MAX_DIGITS {
        table[i] = table[i - 1] * 3;
        i += 1;
    }
    table
};

/// `SHORTEST[b]` is the number of digits of the smallest `b`-bit number.
const SHORTEST: [u8; 65] = {
    let mut table = [0; 65];
    let mut b = 1;
    while b <= 64 {
        let mut digits = 1;
        while digits < MAX_DIGITS && POWERS[digits] <= 1 << (b - 1) {
            digits += 1;
        }
        table[b] = digits as u8;
        b += 1;
    }
    table
};

/// Number of base-3 digits, zero for zero.
#[inline]
pub(crate) fn digits(high: u64) -> usize {
    let shortest = usize::from(SHORTEST[(64 - high.leading_zeros()) as usize]);
    // Numbers of equal bit length differ by less than a factor of two, so at
    // most one power of three lies between them.
    shortest + usize::from(shortest < MAX_DIGITS && high != 0 && high >= POWERS[shortest])
}

/// Fragments occupied by a high part, delimiter included.
#[inline]
pub(crate) fn fragments(high: u64) -> usize {
    digits(high) + usize::from(high != 0)
}

/// Exchanges the two bits of a fragment. Maps digits to codes and back.
#[inline]
fn swap(code: u64) -> u64 {
    (code & 1) << 1 | code >> 1
}

/// `FOUR[b]` is the value of the four digits stored in byte `b`.
const FOUR: [u8; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut value = 0;
        let mut i = 4;
        while i > 0 {
            i -= 1;
            let code = byte >> (2 * i) & 3;
            value = 3 * value + ((code & 1) << 1 | code >> 1);
        }
        // Bytes containing a delimiter are never looked up.
        table[byte] = value as u8;
        byte += 1;
    }
    table
};

/// Decodes the high part of `local`, which must have one.
#[inline]
pub(crate) fn read_high(layout: &Layout, chunk: &Chunk, local: usize) -> Result<u64, Error> {
    let rank = layout.rank(&chunk.0, local);
    let (start, end) = layout.segment(&chunk.0, rank).ok_or(Error::Invariant)?;
    decode(layout, chunk, start, end)
}

/// Decodes the digits in `start..end`, none of which may be a delimiter.
/// Rejects anything that is not canonical.
#[inline]
fn decode(layout: &Layout, chunk: &Chunk, start: usize, end: usize) -> Result<u64, Error> {
    if start >= end || end - start > MAX_DIGITS - 1 {
        // High parts have at most 63 bits, hence at most 40 digits.
        return Err(Error::Invariant);
    }
    let digit = |f: usize| swap(bits::get(&chunk.0, layout.fragment_at(f), 2));
    let mut value = digit(end - 1);
    if value == 0 {
        return Err(Error::Invariant);
    }
    let mut at = end - 1;
    while at - start >= 4 {
        at -= 4;
        let byte = bits::get(&chunk.0, layout.fragment_at(at), 8);
        value = 81 * value + u64::from(FOUR[byte as usize]);
    }
    while at > start {
        at -= 1;
        value = 3 * value + digit(at);
    }
    // Forty digits stay below 3^40 < 2^64, so nothing has wrapped.
    if value <= u64::MAX >> layout.stub_bits() {
        Ok(value)
    } else {
        Err(Error::Invariant)
    }
}

/// Position at which extension `rank` starts or would start.
#[inline]
fn start_of(layout: &Layout, chunk: &Chunk, rank: usize) -> Result<usize, Error> {
    match rank.checked_sub(1) {
        None => Ok(0),
        Some(previous) => {
            let end = layout.select(&chunk.0, previous).ok_or(Error::Invariant)?;
            Ok(end + 1)
        }
    }
}

/// Adds one to a counter of an inline chunk whose stub is all ones. Returns
/// the new chunk and the number of fragments added, or `None` if the pool is
/// too small.
pub(crate) fn carry(
    layout: &Layout,
    chunk: &Chunk,
    local: usize,
) -> Result<Option<(Chunk, usize)>, Error> {
    let mut next = *chunk;
    bits::put(&mut next.0, layout.stub_at(local), layout.stub_bits(), 0);
    let rank = layout.rank(&chunk.0, local);
    let (at, len, value) = if layout.overflows(&chunk.0, local) {
        let (start, end) = layout.segment(&chunk.0, rank).ok_or(Error::Invariant)?;
        let top = u64::MAX >> layout.stub_bits();
        if end - start >= digits(top) && decode(layout, chunk, start, end)? == top {
            return Err(Error::CountOverflow);
        }
        for fragment in start..end {
            let at = layout.fragment_at(fragment);
            match swap(bits::get(&next.0, at, 2)) {
                2 => bits::put(&mut next.0, at, 2, 0),
                digit => {
                    bits::put(&mut next.0, at, 2, swap(digit + 1));
                    return Ok(Some((next, 0)));
                }
            }
        }
        // All digits were two: a new leading one goes before the delimiter.
        (end, 1, swap(1))
    } else {
        bits::assign(&mut next.0, layout.overflow_at(local), true);
        let start = start_of(layout, chunk, rank)?;
        (start, 2, swap(1) | DELIMITER << 2)
    };
    if layout.used(&chunk.0) + len > layout.fragments() {
        return Ok(None);
    }
    bits::insert(&mut next.0, layout.fragment_at(at), 2 * len, value);
    Ok(Some((next, len)))
}

/// Subtracts one from a counter of an inline chunk whose stub is zero.
/// Returns the new chunk and the number of fragments removed.
pub(crate) fn borrow(
    layout: &Layout,
    chunk: &Chunk,
    local: usize,
) -> Result<(Chunk, usize), Error> {
    if !layout.overflows(&chunk.0, local) {
        return Err(Error::Underflow);
    }
    let mut next = *chunk;
    let ones = layout.stub_max();
    bits::put(&mut next.0, layout.stub_at(local), layout.stub_bits(), ones);
    let rank = layout.rank(&chunk.0, local);
    let (start, end) = layout.segment(&chunk.0, rank).ok_or(Error::Invariant)?;
    for fragment in start..end {
        let at = layout.fragment_at(fragment);
        match swap(bits::get(&next.0, at, 2)) {
            0 => bits::put(&mut next.0, at, 2, swap(2)),
            1 if fragment + 1 == end => {
                // The leading digit vanishes, with the delimiter if it was
                // the only one.
                let len = 1 + usize::from(start == fragment);
                bits::remove(&mut next.0, at, 2 * len);
                if len == 2 {
                    bits::assign(&mut next.0, layout.overflow_at(local), false);
                }
                return Ok((next, len));
            }
            digit => {
                bits::put(&mut next.0, at, 2, swap(digit - 1));
                return Ok((next, 0));
            }
        }
    }
    Err(Error::Invariant)
}

/// Writes stubs and overflow bits. The pool stays empty.
pub(crate) fn pack_low(layout: &Layout, values: &[u64]) -> Chunk {
    let mut chunk = Chunk::EMPTY;
    for (local, &value) in values.iter().enumerate() {
        bits::put(
            &mut chunk.0,
            layout.stub_at(local),
            layout.stub_bits(),
            value,
        );
        let high = value >> layout.stub_bits();
        bits::assign(&mut chunk.0, layout.overflow_at(local), high != 0);
    }
    chunk
}

/// Pool space needed by a set of counters.
pub(crate) fn demand(layout: &Layout, values: &[u64]) -> usize {
    values
        .iter()
        .map(|value| fragments(value >> layout.stub_bits()))
        .sum()
}

/// Packs up to one chunk of counters, or returns `None` if the pool is too
/// small. The encoding of a given set of counters is unique.
pub(crate) fn pack(layout: &Layout, values: &[u64]) -> Option<Chunk> {
    if demand(layout, values) > layout.fragments() {
        return None;
    }
    let mut chunk = pack_low(layout, values);
    let mut at = 0;
    let mut push = |code| {
        bits::put(&mut chunk.0, layout.fragment_at(at), 2, code);
        at += 1;
    };
    for value in values {
        let mut high = value >> layout.stub_bits();
        if high == 0 {
            continue;
        }
        while high != 0 {
            push(swap(high % 3));
            high /= 3;
        }
        push(DELIMITER);
    }
    Some(chunk)
}

/// Unpacks an inline chunk and checks that it is canonical.
pub(crate) fn unpack(
    layout: &Layout,
    chunk: &Chunk,
    out: &mut [u64; MAX_COUNTERS],
) -> Result<(), Error> {
    out.fill(0);
    if chunk.has_tail() || !layout.is_padded(chunk) {
        return Err(Error::Invariant);
    }
    let mut start = 0;
    let mut extensions = 0;
    for (local, slot) in out.iter_mut().enumerate().take(layout.counters()) {
        *slot = layout.stub(&chunk.0, local);
        if layout.overflows(&chunk.0, local) {
            let end = layout
                .select(&chunk.0, extensions)
                .ok_or(Error::Invariant)?;
            *slot |= decode(layout, chunk, start, end)? << layout.stub_bits();
            start = end + 1;
            extensions += 1;
        }
    }
    let rest = layout.fragment_at(start)..layout.fragment_at(layout.fragments());
    if bits::count(&chunk.0, rest.start, rest.end) == 0 {
        Ok(())
    } else {
        Err(Error::Invariant)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::oracle::Rng;
    use crate::testing::stride;
    use crate::vale::layout::every_layout;

    /// Straightforward encoder over single bits, written from the format
    /// description only.
    fn naive_pack(c: usize, s: usize, values: &[u64]) -> Option<Vec<bool>> {
        let mut bits = Vec::new();
        let value = |i: usize| u128::from(values.get(i).copied().unwrap_or(0));
        for i in 0..c {
            bits.extend((0..s).map(|b| value(i) >> b & 1 == 1));
        }
        bits.extend((0..c).map(|i| value(i) >> s > 0));
        if bits.len() % 2 == 1 {
            bits.push(false);
        }
        for i in 0..c {
            let mut high = value(i) >> s;
            if high == 0 {
                continue;
            }
            while high > 0 {
                bits.extend(match high % 3 {
                    0 => [false, false],
                    1 => [false, true],
                    _ => [true, false],
                });
                high /= 3;
            }
            bits.extend([true, true]);
        }
        (bits.len() <= 511).then(|| {
            bits.resize(512, false);
            bits
        })
    }

    fn to_bools(chunk: &Chunk) -> Vec<bool> {
        (0..512)
            .map(|i| chunk.0[i / 64] >> (i % 64) & 1 == 1)
            .collect()
    }

    fn interesting(s: usize) -> Vec<u64> {
        let mut wide: Vec<u128> = vec![0, 1, (1 << s) - 1, 1 << s, (1 << s) + 1];
        let mut power = 1_u128;
        while power << s <= 1 << 64 {
            wide.extend([(power << s).wrapping_sub(1), power << s, (power << s) + 1]);
            wide.extend([(power << s) + (1 << s), (2 * power) << s]);
            power *= 3;
        }
        wide.push(u128::from(u64::MAX));
        wide.retain(|&v| v <= u128::from(u64::MAX));
        wide.into_iter().map(|v| v as u64).collect()
    }

    fn check(layout: &Layout, values: &[u64]) -> bool {
        let packed = pack(layout, values);
        let naive = naive_pack(layout.counters(), layout.stub_bits(), values);
        assert_eq!(packed.as_ref().map(to_bools), naive);
        let Some(chunk) = packed else { return false };
        let mut out = [1; MAX_COUNTERS];
        unpack(layout, &chunk, &mut out).unwrap();
        assert_eq!(&out[..values.len()], values);
        assert!(out[values.len()..].iter().all(|&v| v == 0));
        for (local, &value) in values.iter().enumerate() {
            let mut read = layout.stub(&chunk.0, local);
            if layout.overflows(&chunk.0, local) {
                read |= read_high(layout, &chunk, local).unwrap() << layout.stub_bits();
            }
            assert_eq!(read, value);
        }
        true
    }

    #[test]
    fn digit_counts_match_division() {
        let slow = |mut v: u64| {
            let mut n = 0;
            while v > 0 {
                v /= 3;
                n += 1;
            }
            n
        };
        for v in (0..100_000)
            .step_by(stride(997))
            .chain(interesting(1))
            .chain([1 << 63, u64::MAX])
        {
            assert_eq!(digits(v), slow(v), "{v}");
        }
        for b in 0..64 {
            for v in [1_u64 << b, (1_u64 << b) - 1, (1_u64 << b) + 1] {
                assert_eq!(digits(v), slow(v));
            }
        }
        for p in POWERS {
            for v in [p - 1, p, p + 1] {
                assert_eq!(digits(v), slow(v));
            }
        }
        assert_eq!(
            (digits(u64::MAX), fragments(u64::MAX), fragments(0)),
            (41, 42, 0)
        );
    }

    #[test]
    fn worked_example() {
        let layout = Layout::new(1, 5).unwrap();
        let chunk = pack(&layout, &[181]).unwrap();
        assert_eq!(layout.stub(&chunk.0, 0), 21);
        let codes = [0, 1, 2].map(|f| bits::get(&chunk.0, layout.fragment_at(f), 2));
        assert_eq!(codes, [1, 2, 3]);
        assert_eq!(read_high(&layout, &chunk, 0), Ok(5));
    }

    #[test]
    fn every_stub_length_and_boundary_value() {
        for layout in every_layout() {
            let s = layout.stub_bits();
            let c = layout.counters();
            for value in interesting(s).into_iter().step_by(stride(37)) {
                for local in [0, c / 2, c - 1] {
                    let mut values = vec![0; c];
                    values[local] = value;
                    assert!(check(&layout, &values) || value >> s >= POWERS[30]);
                }
            }
        }
    }

    #[test]
    fn random_chunks_in_every_layout() {
        let mut rng = Rng::new(11);
        let rounds = 60;
        let (mut packed, mut refused) = (0, 0);
        for layout in every_layout() {
            for round in (0..rounds).step_by(stride(13)) {
                // Skewed magnitudes, from all-stub to overfull.
                let spread = 1 + round % 24;
                let values: Vec<u64> = (0..layout.counters())
                    .map(|_| {
                        let shift = 64 - layout.stub_bits() as u64;
                        let extra = rng.below(spread).min(shift);
                        let top = (layout.stub_bits() as u64 + extra).min(64);
                        rng.next() >> (64 - top)
                    })
                    .collect();
                if check(&layout, &values) {
                    packed += 1;
                } else {
                    refused += 1;
                }
            }
        }
        assert!(
            cfg!(miri) || packed > 1000 && refused > 50,
            "{packed} {refused}"
        );
    }

    #[test]
    fn pool_can_be_filled_exactly_but_not_exceeded() {
        for layout in every_layout() {
            let (c, s, mut left) = (layout.counters(), layout.stub_bits(), layout.fragments());
            let widest = digits(u64::MAX >> s);
            let mut values = vec![0; c];
            for value in &mut values {
                if left < 2 {
                    break;
                }
                // Never strand a single fragment.
                let mut take = left.min(widest + 1);
                if left - take == 1 {
                    take -= 1;
                }
                if take < 2 {
                    break;
                }
                *value = POWERS[take - 2] << s;
                left -= take;
            }
            if left > 0 {
                continue;
            }
            assert_eq!(demand(&layout, &values), layout.fragments());
            assert!(check(&layout, &values));
            // One more fragment anywhere must be refused.
            let grown = values.iter().position(|&v| digits(v >> s) < widest);
            if let Some(i) = grown {
                values[i] = (values[i] * 3).max(1 << s);
                assert!(!check(&layout, &values));
            }
        }
    }

    /// Stepping in place and repacking from scratch give the same bits.
    #[test]
    fn local_steps_match_repacking() {
        let mut rng = Rng::new(31);
        let (mut moved, mut full) = (0, 0);
        for layout in every_layout() {
            let (c, s) = (layout.counters(), layout.stub_bits());
            for round in 0..40_u64 {
                let mut values: Vec<u64> = (0..c)
                    .map(|_| rng.next() >> (64 - (s as u64 + rng.below(1 + round / 4)).min(64)))
                    .collect();
                let local = rng.below(c as u64) as usize;
                // Next to a power of three, or anywhere.
                let high = match round % 4 {
                    0 => 0,
                    1 => POWERS[rng.below(12) as usize] - 1,
                    2 => POWERS[rng.below(12) as usize],
                    _ => rng.below(200),
                } & u64::MAX >> s;
                values[local] = high << s | layout.stub_max();
                let Some(low) = pack(&layout, &values) else {
                    continue;
                };
                let mut raised = values.clone();
                let Some(value) = raised[local].checked_add(1) else {
                    let result = carry(&layout, &low, local);
                    assert_eq!(result, Err(Error::CountOverflow));
                    continue;
                };
                raised[local] = value;
                let added = demand(&layout, &raised) - demand(&layout, &values);
                let expected = pack(&layout, &raised);
                assert_eq!(
                    carry(&layout, &low, local),
                    Ok(expected.map(|chunk| (chunk, added)))
                );
                if let Some(high) = expected {
                    assert_eq!(layout.used(&high.0), demand(&layout, &raised));
                    assert_eq!(borrow(&layout, &high, local), Ok((low, added)));
                    moved += usize::from(added > 0);
                } else {
                    full += 1;
                }
            }
            assert_eq!(borrow(&layout, &Chunk::EMPTY, 0), Err(Error::Underflow));
        }
        assert!(cfg!(miri) || moved > 10_000 && full > 50, "{moved} {full}");
    }

    #[test]
    fn digit_table_matches_the_definition() {
        for (byte, &value) in FOUR.iter().enumerate() {
            let codes = [0, 2, 4, 6].map(|shift| byte as u64 >> shift & 3);
            if !codes.contains(&DELIMITER) {
                let digits = codes.map(|code| [0, 2, 1][code as usize]);
                let expected = digits.iter().rev().fold(0, |v, d| 3 * v + d);
                assert_eq!(u64::from(value), expected);
            }
        }
    }

    /// Independent scan for rank and select.
    #[test]
    fn rank_and_select_match_a_scan() {
        let mut rng = Rng::new(5);
        for layout in every_layout() {
            for _ in 0..3 {
                let words: bits::Words = std::array::from_fn(|_| rng.next() | rng.next());
                let mut ones = 0;
                for local in 0..layout.counters() {
                    assert_eq!(layout.rank(&words, local), ones);
                    ones += usize::from(layout.overflows(&words, local));
                }
                let ends: Vec<usize> = (0..layout.fragments())
                    .filter(|&f| bits::get(&words, layout.fragment_at(f), 2) == DELIMITER)
                    .collect();
                for (index, &end) in ends.iter().enumerate() {
                    assert_eq!(layout.select(&words, index), Some(end));
                }
                assert_eq!(layout.select(&words, ends.len()), None);
                for (index, &end) in ends.iter().enumerate() {
                    let start = if index == 0 { 0 } else { ends[index - 1] + 1 };
                    assert_eq!(layout.segment(&words, index), Some((start, end)));
                }
                assert_eq!(layout.segment(&words, ends.len()), None);
            }
        }
    }

    #[test]
    fn malformed_chunks_are_rejected() {
        let layout = Layout::new(3, 5).unwrap();
        let with = |overflow: u64, codes: &[u64]| {
            let mut chunk = Chunk::EMPTY;
            for local in 0..3 {
                bits::assign(
                    &mut chunk.0,
                    layout.overflow_at(local),
                    overflow >> local & 1 == 1,
                );
            }
            for (i, &code) in codes.iter().enumerate() {
                bits::put(&mut chunk.0, layout.fragment_at(i), 2, code);
            }
            let mut out = [0; MAX_COUNTERS];
            unpack(&layout, &chunk, &mut out).map(|()| [out[0], out[1], out[2]])
        };
        // 01 followed by 10 contains 11 across a fragment boundary.
        assert_eq!(with(0b001, &[2, 1, 3]), Ok([(1 + 2 * 3) << 5, 0, 0]));
        assert_eq!(with(0b001, &[1, 2, 3]), Ok([(2 + 3) << 5, 0, 0]));
        assert_eq!(with(0b110, &[2, 3, 1, 3]), Ok([0, 1 << 5, 2 << 5]));
        assert_eq!(with(0b000, &[]), Ok([0, 0, 0]));
        for (overflow, codes) in [
            (0b001, vec![]),           // missing extension
            (0b001, vec![2, 1]),       // no delimiter
            (0b001, vec![3]),          // empty extension
            (0b011, vec![2, 3, 3]),    // empty second extension
            (0b001, vec![2, 0, 3]),    // leading zero digit
            (0b001, vec![0, 3]),       // zero with an extension
            (0b001, vec![2, 3, 2, 3]), // more extensions than flags
            (0b001, vec![2, 3, 2]),    // garbage behind the last delimiter
            (0b000, vec![2, 3]),       // extension without a flag
            (0b011, vec![2, 3]),       // fewer extensions than flags
        ] {
            assert_eq!(with(overflow, &codes), Err(Error::Invariant), "{codes:?}");
        }
        // 3^38 - 1 needs 38 digits and exceeds 59 bits; 42 digits exceed u64.
        for len in [38, 40, 41, 42, 60] {
            let mut codes = vec![1; len];
            codes.push(DELIMITER);
            assert_eq!(with(0b001, &codes), Err(Error::Invariant), "{len}");
        }
        // The largest accepted high part is 2^59 - 1.
        let codes_of = |mut high: u64| {
            let mut codes = Vec::new();
            while high > 0 {
                codes.push(swap(high % 3));
                high /= 3;
            }
            codes.push(DELIMITER);
            codes
        };
        let top = u64::MAX >> 5;
        assert_eq!(with(0b001, &codes_of(top)), Ok([top << 5, 0, 0]));
        assert_eq!(with(0b001, &codes_of(top + 1)), Err(Error::Invariant));
        // Bits outside every field.
        let odd = Layout::new(1, 2).unwrap();
        for at in [3, 510, 511] {
            let mut chunk = Chunk::EMPTY;
            bits::assign(&mut chunk.0, at, true);
            let mut out = [0; MAX_COUNTERS];
            assert_eq!(unpack(&odd, &chunk, &mut out), Err(Error::Invariant));
        }
    }

    /// Any bit pattern either decodes to counters that pack back to the same
    /// bits or is rejected.
    #[test]
    fn decoding_is_total_and_canonical() {
        let mut rng = Rng::new(17);
        let mut accepted = 0;
        for layout in every_layout() {
            for round in 0..20 {
                let mut values = vec![0; layout.counters()];
                for value in &mut values {
                    *value = rng.next() >> (64 - layout.stub_bits().min(60) as u64 - rng.below(4));
                }
                let mut chunk = pack(&layout, &values).unwrap_or(Chunk::EMPTY);
                for _ in 0..round % 4 {
                    chunk.0[rng.below(8) as usize] ^= 1 << rng.below(64);
                }
                for local in 0..layout.counters() {
                    let _ = read_high(&layout, &chunk, local);
                }
                let mut out = [0; MAX_COUNTERS];
                if unpack(&layout, &chunk, &mut out).is_ok() {
                    accepted += 1;
                    assert_eq!(pack(&layout, &out[..layout.counters()]), Some(chunk));
                }
            }
        }
        assert!(cfg!(miri) || accepted > 10_000, "{accepted}");
    }
}
