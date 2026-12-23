//! Chunk codec: arbitrary bits must decode without a panic, accepted chunks
//! must be canonical, and local updates must equal packing from scratch.
#![no_main]
#![allow(dead_code)]

use libfuzzer_sys::fuzz_target;

// The product's own source files. They need nothing but `Error`.
#[path = "../../src/error.rs"]
mod error;
pub use error::Error;
#[path = "../../src/vale"]
mod vale {
    pub(crate) mod bits;
    pub(crate) mod layout;
    pub(crate) mod trits;
}
use vale::layout::{Chunk, Layout, MAX_COUNTERS};
use vale::trits;

fn word(bytes: &[u8]) -> u64 {
    let mut word = [0; 8];
    word[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(word)
}

fuzz_target!(|data: &[u8]| {
    let [stub, counters, mode, rest @ ..] = data else {
        return;
    };
    let stub = 1 + usize::from(*stub) % 63;
    let counters = 1 + usize::from(*counters) % Layout::max_counters(stub);
    let layout = Layout::new(counters, stub).unwrap();
    if mode % 2 == 0 {
        arbitrary_bits(&layout, rest);
    } else {
        updates(&layout, rest);
    }
});

fn arbitrary_bits(layout: &Layout, data: &[u8]) {
    let mut chunk = Chunk::EMPTY;
    for (word_, bytes) in chunk.0.iter_mut().zip(data.chunks(8)) {
        *word_ = word(bytes);
    }
    let mut out = [0; MAX_COUNTERS];
    let accepted = trits::unpack(layout, &chunk, &mut out).is_ok();
    let values = &out[..layout.counters()];
    if accepted {
        assert_eq!(trits::pack(layout, values), Some(chunk));
    }
    for (local, &value) in values.iter().enumerate() {
        let high = layout
            .overflows(&chunk.0, local)
            .then(|| trits::read_high(layout, &chunk, local));
        let _ = trits::carry(layout, &chunk, local);
        let _ = trits::borrow(layout, &chunk, local);
        if accepted {
            let high = high.map_or(0, |high| high.unwrap());
            assert_eq!(
                layout.stub(&chunk.0, local) | high << layout.stub_bits(),
                value
            );
        }
    }
}

/// Nine bytes per counter to set, then one byte per update.
fn updates(layout: &Layout, data: &[u8]) {
    let mut values = vec![0_u64; layout.counters()];
    let count = usize::from(data.first().copied().unwrap_or(0)) % 16;
    let mut data = data.get(1..).unwrap_or(&[]);
    for _ in 0..count {
        let Some((record, rest)) = data.split_at_checked(9) else {
            break;
        };
        // The first byte also picks a magnitude, or small values are rare.
        let shift = u32::from(record[0]) / 4;
        values[usize::from(record[0]) % layout.counters()] = word(&record[1..]) >> shift;
        data = rest;
    }
    let Some(mut chunk) = trits::pack(layout, &values) else {
        return;
    };
    for &byte in data {
        let local = usize::from(byte / 2) % layout.counters();
        let stub = layout.stub(&chunk.0, local);
        let mut next = values.clone();
        let used = trits::demand(layout, &values);
        if byte % 2 == 0 {
            // Move to the top of the stub first so that every step carries.
            next[local] += layout.stub_max() - stub;
            chunk = trits::pack(layout, &next).unwrap();
            values = next.clone();
            match next[local].checked_add(1) {
                Some(value) => next[local] = value,
                None => {
                    assert_eq!(
                        trits::carry(layout, &chunk, local),
                        Err(Error::CountOverflow)
                    );
                    continue;
                }
            }
            match (
                trits::carry(layout, &chunk, local),
                trits::pack(layout, &next),
            ) {
                (Ok(Some((local_, added))), Some(packed)) => {
                    assert_eq!(local_, packed);
                    assert_eq!(used + added, trits::demand(layout, &next));
                    (chunk, values) = (packed, next);
                }
                (Ok(None), None) => {}
                (got, want) => panic!("{got:?} {want:?}"),
            }
        } else {
            next[local] -= stub;
            chunk = trits::pack(layout, &next).unwrap();
            values = next.clone();
            if next[local] == 0 {
                assert_eq!(trits::borrow(layout, &chunk, local), Err(Error::Underflow));
                continue;
            }
            next[local] -= 1;
            let (got, removed) = trits::borrow(layout, &chunk, local).unwrap();
            assert_eq!(Some(got), trits::pack(layout, &next));
            assert_eq!(used - removed, trits::demand(layout, &next));
            (chunk, values) = (got, next);
        }
    }
}
