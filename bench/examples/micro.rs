//! Criterion microbenchmarks. An example rather than a bench target because
//! Cargo sets `cfg(test)` for the latter, which would pull in the unit tests.
//!
//! `cargo run --release --example micro -- --bench`
#![allow(dead_code)]

include!("internals.in");
#[path = "../src/clock.rs"]
mod clock;
#[path = "../../src/testing/oracle.rs"]
mod oracle;

use criterion::measurement::{Measurement, ValueFormatter, WallTime};
use criterion::{BatchSize, BenchmarkId, Criterion};
use oracle::Rng;
use std::hint::black_box;
use std::time::Duration;
use vale::layout::{Chunk, Layout, MAX_COUNTERS};
use vale::{bits, trits, Level, Scratch};

/// CPU time of this thread instead of elapsed time, because the machine may be
/// busy with something else.
struct CpuTime;

impl Measurement for CpuTime {
    type Intermediate = Duration;
    type Value = Duration;

    fn start(&self) -> Duration {
        clock::cpu()
    }
    fn end(&self, start: Duration) -> Duration {
        clock::cpu() - start
    }
    fn add(&self, a: &Duration, b: &Duration) -> Duration {
        *a + *b
    }
    fn zero(&self) -> Duration {
        Duration::ZERO
    }
    fn to_f64(&self, value: &Duration) -> f64 {
        value.as_nanos() as f64
    }
    fn formatter(&self) -> &dyn ValueFormatter {
        WallTime.formatter()
    }
}

/// Counters whose extensions use about `percent` of the pool, with `target`
/// at local index 32.
fn chunk(layout: &Layout, percent: usize, target: u64) -> (Vec<u64>, Chunk) {
    let mut rng = Rng::new(percent as u64);
    let mut values: Vec<u64> = (0..layout.counters())
        .map(|_| rng.below(layout.stub_max() + 1))
        .collect();
    values[32] = target;
    let mut order: Vec<usize> = (0..layout.counters()).filter(|&i| i != 32).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i as u64 + 1) as usize);
    }
    for i in order {
        let mut next = values.clone();
        next[i] += (1 + rng.below(8)) << layout.stub_bits();
        if 100 * trits::demand(layout, &next) > percent * layout.fragments() {
            break;
        }
        values = next;
    }
    let chunk = trits::pack(layout, &values).expect("fits");
    (values, chunk)
}

fn codec(c: &mut Criterion<CpuTime>) {
    let layout = Layout::DEFAULT;
    let s = layout.stub_bits();
    let top = layout.stub_max();
    let mut group = c.benchmark_group("codec");
    let (_, plain) = chunk(&layout, 50, 7);
    group.bench_function("stub-increment", |b| {
        b.iter(|| {
            let mut words = black_box(plain).0;
            bits::increment(&mut words, layout.stub_at(black_box(32)));
            words
        })
    });
    for percent in [10, 80] {
        let (values, first) = chunk(&layout, percent, top);
        let id = |name| BenchmarkId::new(name, percent);
        group.bench_function(id("carry-new-extension"), |b| {
            b.iter(|| trits::carry(&layout, black_box(&first), black_box(32)))
        });
        // The same step by unpacking and packing the whole chunk.
        group.bench_function(id("carry-by-repacking"), |b| {
            b.iter(|| {
                let mut out = [0; MAX_COUNTERS];
                trits::unpack(&layout, black_box(&first), &mut out).unwrap();
                out[black_box(32)] += 1;
                trits::pack(&layout, &out[..layout.counters()])
            })
        });
        let mut raised = values.clone();
        raised[32] += 1;
        let raised = trits::pack(&layout, &raised).unwrap();
        group.bench_function(id("borrow-last-digit"), |b| {
            b.iter(|| trits::borrow(&layout, black_box(&raised), black_box(32)))
        });
        // 3^4 - 1 to 3^4: every digit changes and one is added.
        let (_, long) = chunk(&layout, percent, (80 << s) | top);
        group.bench_function(id("carry-power-of-three"), |b| {
            b.iter(|| trits::carry(&layout, black_box(&long), black_box(32)))
        });
        group.bench_function(id("rank"), |b| {
            b.iter(|| layout.rank(&black_box(&long).0, black_box(48)))
        });
        group.bench_function(id("select"), |b| {
            b.iter(|| layout.select(&black_box(&long).0, black_box(3)))
        });
        group.bench_function(id("read-high"), |b| {
            b.iter(|| trits::read_high(&layout, black_box(&long), black_box(32)))
        });
    }
    group.finish();
}

fn tails(c: &mut Criterion<CpuTime>) {
    let mut group = c.benchmark_group("tail");
    // 96 counters with 3-bit stubs leave 63 fragments. 31 counters of eight
    // take 62 of them; one more extension does not fit.
    let layout = Layout::new(96, 3).unwrap();
    let key = |slot| {
        (0..)
            .find(|&k| address::slot(k, 7, 0, 128) == slot)
            .unwrap()
    };
    let slots: Vec<_> = (0..32)
        .map(|i| address::Slots::of(key(i), 7, 128, 1))
        .collect();
    let mut scratch = Scratch::new(1).unwrap();
    let mut level = Level::new(128, 1, layout).unwrap();
    for (i, slots) in slots.iter().enumerate() {
        for _ in 0..if i < 31 { 8 } else { 7 } {
            level.increment(slots, &mut scratch).unwrap();
        }
    }
    assert_eq!(level.tail_chunks(), 0);
    group.bench_function("spill", |b| {
        b.iter_batched_ref(
            || level.repacked(layout).unwrap(),
            |level| level.increment(&slots[31], &mut scratch).unwrap(),
            BatchSize::SmallInput,
        )
    });
    level.increment(&slots[31], &mut scratch).unwrap();
    assert_eq!(level.tail_chunks(), 1);
    group.bench_function("update-in-tail", |b| {
        b.iter(|| {
            level.increment(&slots[black_box(3)], &mut scratch).unwrap();
            level.decrement(&slots[black_box(3)], &mut scratch).unwrap();
        })
    });
    // The tail goes once the extensions fit three quarters of the pool, which
    // is 23 of them. Copies would be packed afresh, so replay the steps.
    group.bench_function("release", |b| {
        b.iter_batched_ref(
            || {
                let mut level = level.repacked(layout).unwrap();
                for slots in slots[24..].iter().rev() {
                    level.decrement(slots, &mut scratch).unwrap();
                }
                assert_eq!(level.tail_chunks(), 1);
                (level, Scratch::new(1).unwrap())
            },
            |(level, scratch)| {
                level.decrement(&slots[23], scratch).unwrap();
                assert_eq!(level.tail_chunks(), 0);
            },
            BatchSize::SmallInput,
        )
    });
    group.finish();
}

fn filled(depth: usize, width: usize, items: u64) -> SublimeCms {
    let mut s = SublimeCms::new(Config {
        width,
        depth,
        growth: Growth::Fixed,
        mode: Mode::Turnstile,
        ..Config::default()
    })
    .unwrap();
    let mut rng = Rng::new(1);
    for _ in 0..items {
        let key = (rng.below(1 << 14) * rng.below(1 << 14)) >> 14;
        s.insert(key).unwrap();
    }
    s
}

fn sketch(c: &mut Criterion<CpuTime>) {
    let mut group = c.benchmark_group("sketch");
    for depth in [1, 3, 5] {
        let mut s = filled(depth, 4096, 200_000);
        let mut key = 0;
        group.bench_function(BenchmarkId::new("estimate", depth), |b| {
            b.iter(|| {
                key = (key + 7919) & 0x3fff;
                s.estimate(black_box(key))
            })
        });
        group.bench_function(BenchmarkId::new("insert-and-remove", depth), |b| {
            b.iter(|| {
                key = (key + 7919) & 0x3fff;
                s.insert(black_box(key)).unwrap();
                s.remove_known(black_box(key)).unwrap();
            })
        });
    }
    // Whole-level work, per level of 3 x 4096 counters.
    let mut s = filled(3, 4096, 200_000);
    group.bench_function("retune-3x4096", |b| b.iter(|| s.retune().unwrap()));
    group.bench_function("validate-3x4096", |b| b.iter(|| s.validate().unwrap()));
    // One insertion past the threshold and one deletion below the midpoint.
    let edge = 200_000;
    let mut s = SublimeCms::new(Config {
        width: 4096,
        depth: 3,
        growth: Growth::Linear { first: edge },
        mode: Mode::Turnstile,
        ..Config::default()
    })
    .unwrap();
    let mut rng = Rng::new(1);
    let keys: Vec<u64> = (0..=edge).map(|_| rng.below(1 << 14)).collect();
    keys[..edge as usize]
        .iter()
        .for_each(|&k| s.insert(k).unwrap());
    group.bench_function("grow-3x4096", |b| {
        b.iter_custom(|rounds| {
            let mut total = Duration::ZERO;
            for _ in 0..rounds {
                let start = clock::cpu();
                s.insert(keys[0]).unwrap();
                total += clock::cpu() - start;
                shrink_back(&mut s, &keys);
            }
            total
        })
    });
    group.bench_function("contract-to-3x4096", |b| {
        b.iter_custom(|rounds| {
            let mut total = Duration::ZERO;
            for _ in 0..rounds {
                s.insert(keys[0]).unwrap();
                total += shrink_back(&mut s, &keys);
            }
            total
        })
    });
    group.finish();
}

/// From just above the threshold down through the contraction and back up to
/// the threshold. Returns the time of the deletion that contracts.
fn shrink_back(s: &mut SublimeCms, keys: &[u64]) -> Duration {
    let half = (keys.len() - 1) / 2;
    s.remove_known(keys[0]).unwrap();
    for &key in &keys[half..keys.len() - 1] {
        s.remove_known(key).unwrap();
    }
    let start = clock::cpu();
    s.remove_known(keys[0]).unwrap();
    let taken = clock::cpu() - start;
    assert_eq!(s.width(), 4096);
    s.insert(keys[0]).unwrap();
    for &key in &keys[half..keys.len() - 1] {
        s.insert(key).unwrap();
    }
    taken
}

/// Mapping strings to `u64` is the caller's work and costs extra.
fn prehash(c: &mut Criterion<CpuTime>) {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    let text = "user:1234567:page:42";
    let state = BuildHasherDefault::<DefaultHasher>::default();
    let mut group = c.benchmark_group("prehash");
    group.bench_function("std-siphash-20-bytes", |b| {
        b.iter(|| state.hash_one(black_box(text)))
    });
    group.bench_function("std-siphash-u64-pair", |b| {
        b.iter(|| state.hash_one(black_box((17_u64, 42_u64))))
    });
    group.finish();
}

fn main() {
    let mut c = Criterion::default()
        .with_measurement(CpuTime)
        .warm_up_time(Duration::from_secs(3))
        .measurement_time(Duration::from_secs(5))
        .sample_size(30)
        .without_plots()
        .configure_from_args();
    codec(&mut c);
    tails(&mut c);
    sketch(&mut c);
    prehash(&mut c);
    c.final_summary();
}
