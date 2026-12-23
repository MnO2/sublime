//! System measurements. Prints CSV; `scripts/measure.py` runs the parts,
//! records the environment and writes the report.

mod alloc;
mod clock;
mod dense;
#[path = "../../src/testing/oracle.rs"]
mod oracle;
#[path = "../../src/testing/workload.rs"]
mod workload;

use clock::{cpu, Judge};
use dense::{Dense, Scheduled};
use oracle::{Policy, Rng};
use std::collections::HashMap;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use sublime::{Config, Error, Growth, Mode, SublimeCms};
use workload::{stream, Stream, DELETE, NAMES};

fn policy(growth: Growth) -> Policy {
    match growth {
        Growth::Fixed => None,
        Growth::Sqrt { first } => Some((first, 4)),
        Growth::Linear { first } => Some((first, 2)),
    }
}

fn growth_name(growth: Growth) -> String {
    match growth {
        Growth::Fixed => "fixed,0".into(),
        Growth::Sqrt { first } => format!("sqrt,{first}"),
        Growth::Linear { first } => format!("linear,{first}"),
    }
}

fn growths(width: usize) -> [Growth; 4] {
    let w = width as u64;
    [
        Growth::Fixed,
        Growth::Linear { first: w },
        Growth::Sqrt { first: w * w },
        Growth::Sqrt { first: 4 * w },
    ]
}

fn config(width: usize, depth: usize, seed: u64, growth: Growth, mode: Mode) -> Config {
    Config {
        width,
        depth,
        seed,
        growth,
        mode,
    }
}

/// The seed of repetition `index`, for its stream and its sketches.
///
/// Neighbouring seeds would not do. The key mapping adds the seed to the key,
/// so they only shift the keys by one and nearly repeat the same experiment.
fn repetition(index: u64) -> u64 {
    Rng::new(index).next()
}

/// Error over the keys that are present, each with equal weight.
struct Quality {
    distinct: usize,
    aae: f64,
    /// Median, 95th and 99th percentile, maximum.
    quantiles: [i64; 4],
    under: usize,
    /// Share of 10,000 keys never seen with a nonzero estimate.
    absent: f64,
    /// Mean relative error of the ten most frequent keys.
    hot: f64,
}

fn quality(stream: &Stream, truth: &[u32], estimate: impl Fn(u64) -> u64) -> Quality {
    let present = truth.iter().enumerate().filter(|(_, &count)| count > 0);
    let mut errors = Vec::new();
    let mut top: Vec<(u32, i64)> = Vec::new();
    for (index, &count) in present {
        let error = estimate(stream.key(index as u64)) as i64 - i64::from(count);
        errors.push(error);
        top.push((count, error));
        if top.len() >= 4096 {
            top.sort_unstable_by_key(|&(count, _)| std::cmp::Reverse(count));
            top.truncate(10);
        }
    }
    top.sort_unstable_by_key(|&(count, _)| std::cmp::Reverse(count));
    top.truncate(10);
    let distinct = errors.len();
    let under = errors.iter().filter(|&&error| error < 0).count();
    let total: i64 = errors.iter().map(|error| error.abs()).sum();
    errors.sort_unstable();
    let at = |q: usize| errors.get(distinct * q / 100).copied();
    let last = errors.last().copied().unwrap_or(0);
    let absent = (0..10_000).filter(|i| estimate((1 << 50) + i) > 0).count();
    let hot = top.iter().map(|&(count, e)| e as f64 / f64::from(count));
    Quality {
        distinct,
        aae: total as f64 / distinct as f64,
        quantiles: [at(50), at(95), at(99), Some(last)].map(|q| q.unwrap_or(last)),
        under,
        absent: absent as f64 / 10_000.0,
        hot: hot.sum::<f64>() / top.len() as f64,
    }
}

impl std::fmt::Display for Quality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [median, p95, p99, max] = self.quantiles;
        write!(
            f,
            "{},{:.4},{median},{p95},{p99},{max},{},{:.4},{:.5}",
            self.distinct, self.aae, self.under, self.absent, self.hot
        )
    }
}

fn run(config: Config, stream: &Stream) -> Result<SublimeCms, Error> {
    let mut s = SublimeCms::new(config)?;
    for (add, key) in stream.resolved() {
        if add {
            s.insert(key)?;
        } else {
            s.remove_known(key)?;
        }
    }
    Ok(s)
}

const HEADER: &str =
    "experiment,impl,workload,n,seed,depth,width0,growth,first,total,width,levels,\
distinct,aae,median,p95,p99,max,under,absent_nonzero,hot_relative,\
active_bytes,history_bytes,scratch_bytes,retained_bytes,stub_bits,counters_per_chunk,chunks,\
tail_chunks,expansions,contractions,retunes,retune_skips,status";

fn row(experiment: &str, name: &str, n: usize, c: Config, s: &SublimeCms, q: &Quality) -> String {
    let t = s.stats();
    format!(
        "{experiment},sublime,{name},{n},{},{},{},{},{},{},{},{q},{},{},{},{},{},{},{},{},{},{},{},{},ok",
        c.seed,
        c.depth,
        c.width,
        growth_name(c.growth),
        t.total,
        t.width,
        t.levels,
        t.active_bytes,
        t.history_bytes,
        t.scratch_bytes,
        t.retained_bytes,
        t.stub_bits,
        t.counters_per_chunk,
        t.chunks,
        t.tail_chunks,
        t.expansions,
        t.contractions,
        t.retunes,
        t.retune_skips
    )
}

/// A dense sketch that owns `bytes` and stopped with `status`.
fn dense_row(
    names: [&str; 3],
    n: usize,
    c: Config,
    width: usize,
    q: &Quality,
    bytes: usize,
    status: &str,
) -> String {
    let [experiment, name, workload] = names;
    format!(
        "{experiment},{name},{workload},{n},{},{},{},{},,{width},1,{q},{bytes},0,0,{bytes},,,,,0,0,0,0,{status}",
        c.seed,
        c.depth,
        c.width,
        growth_name(c.growth),
    )
}

/// Runs jobs on `threads` threads and prints their output in order.
fn parallel<J: Sync>(jobs: &[J], threads: usize, work: impl Fn(&J) -> Vec<String> + Sync) {
    let next = AtomicUsize::new(0);
    let done = std::sync::Mutex::new(vec![None; jobs.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(job) = jobs.get(i) else { break };
                let lines = work(job);
                done.lock().unwrap()[i] = Some(lines);
            });
        }
    });
    for lines in done.into_inner().unwrap().into_iter().flatten() {
        lines.iter().for_each(|line| println!("{line}"));
    }
}

/// Every shape, policy and workload. Short streams are also run through dense
/// counters with the same schedule, which must answer the same.
fn accuracy(n: usize, seeds: u64, threads: usize) {
    let mut jobs = Vec::new();
    for name in NAMES {
        for seed in (0..seeds).map(repetition) {
            for width in [64, 1024, 16384] {
                for growth in growths(width) {
                    jobs.push((name, seed, width, growth));
                }
            }
        }
    }
    parallel(&jobs, threads, |&(name, seed, width, growth)| {
        let stream = stream(name, n, seed, policy(growth));
        let truth = stream.truth();
        let mut lines = Vec::new();
        for depth in [1, 3, 5] {
            let c = config(width, depth, seed, growth, Mode::Turnstile);
            let s = run(c, &stream).unwrap();
            let q = quality(&stream, &truth, |key| s.estimate(key));
            assert_eq!(q.under, 0);
            let mut line = row("matrix", name, n, c, &s, &q);
            if n <= 100_000 {
                let mut plain = Scheduled::new(width, depth, seed, growth);
                for (add, key) in stream.resolved() {
                    let done = if add {
                        plain.insert(key)
                    } else {
                        plain.remove(key)
                    };
                    done.unwrap();
                }
                for index in 0..stream.distinct as u64 {
                    let key = stream.key(index);
                    assert_eq!(s.estimate(key), plain.estimate(key));
                }
                line = line.replace(",ok", ",equals-dense");
            }
            lines.push(line);
        }
        lines
    });
}

/// Feeds the stream to a dense `u32` sketch.
fn dense_run(width: usize, c: Config, stream: &Stream, truth: &[u32]) -> (Quality, usize, String) {
    let mut d = Dense::<u32>::new(width, c.depth, c.seed);
    let mut status = "ok".to_string();
    for (i, (add, key)) in stream.resolved().enumerate() {
        let done = if add { d.insert(key) } else { d.remove(key) };
        if let Err(error) = done {
            status = format!("stopped at {i}: {error:?}");
            break;
        }
    }
    (
        quality(stream, truth, |key| d.estimate(key)),
        d.bytes(),
        status,
    )
}

/// What the same bytes buy as dense counters, and how many bytes dense
/// counters need for the same error. The budget is the largest number of bytes
/// that the sketch held at any time or, as a second view, at the end.
fn budget(n: usize, seeds: u64, threads: usize) {
    let mut jobs = Vec::new();
    for name in NAMES {
        for seed in (0..seeds).map(repetition) {
            for growth in [
                Growth::Fixed,
                Growth::Sqrt { first: 4096 },
                Growth::Linear { first: 1024 },
            ] {
                jobs.push((name, seed, growth));
            }
        }
    }
    parallel(&jobs, threads, |&(name, seed, growth)| {
        let width = if growth == Growth::Fixed { 16384 } else { 1024 };
        let stream = stream(name, n, seed, policy(growth));
        let truth = stream.truth();
        let mode = if stream.has_deletions() {
            Mode::Turnstile
        } else {
            Mode::InsertOnly
        };
        let c = config(width, 3, seed, growth, mode);
        let mut s = SublimeCms::new(c).unwrap();
        let mut largest = s.stats().retained_bytes;
        for (i, (add, key)) in stream.resolved().enumerate() {
            let before = s.width();
            let done = if add {
                s.insert(key)
            } else {
                s.remove_known(key)
            };
            done.unwrap();
            if i % 256 == 0 || s.width() != before {
                largest = largest.max(s.stats().retained_bytes);
            }
        }
        let q = quality(&stream, &truth, |key| s.estimate(key));
        let mut lines = vec![row("equal-bytes", name, n, c, &s, &q)];
        // Any width is allowed here, so the budget is met to within 12 bytes.
        for (experiment, budget) in [
            ("equal-bytes", s.stats().retained_bytes),
            ("equal-peak", largest),
        ] {
            let same = (budget / (4 * c.depth)).max(1);
            let (dense, bytes, status) = dense_run(same, c, &stream, &truth);
            let names = [experiment, "dense-u32", name];
            lines.push(dense_row(names, n, c, same, &dense, bytes, &status));
        }
        // The two powers of two around the width with the same error.
        let mut below = None;
        for bits in 4..24 {
            let (dense, bytes, status) = dense_run(1 << bits, c, &stream, &truth);
            let names = ["equal-error", "dense-u32", name];
            let line = dense_row(names, n, c, 1 << bits, &dense, bytes, &status);
            if dense.aae <= q.aae {
                lines.extend(below);
                lines.push(line);
                break;
            }
            below = Some(line);
        }
        lines
    });
}

/// Error and space along a stream, around every expansion and at powers of
/// two of the number of updates.
fn growth_curve(n: usize, threads: usize) {
    let shapes = [
        (1024, Growth::Fixed),
        (1024, Growth::Sqrt { first: 4096 }),
        (1024, Growth::Linear { first: 1024 }),
        // About 32 KiB of 4-byte counters at the start, like the paper's §6.4.
        (2048, Growth::Sqrt { first: 2048 * 2048 }),
    ];
    let mut jobs = Vec::new();
    for name in ["zipf0.0", "zipf1.2", "unique", "regrow"] {
        jobs.extend(shapes.map(|(width, growth)| (name, width, growth)));
    }
    parallel(&jobs, threads, |&(name, width, growth)| {
        let c = config(width, 3, 7, growth, Mode::Turnstile);
        let all = stream(name, n, 7, policy(growth));
        let mut s = SublimeCms::new(c).unwrap();
        let mut lines = Vec::new();
        let seen = Stream {
            ops: Vec::new(),
            distinct: all.distinct,
            names: None,
        };
        let mut truth = vec![0_u32; all.distinct];
        for (i, &op) in all.ops.iter().enumerate() {
            let width = s.width();
            let snapshot = |s: &SublimeCms, truth: &[u32], done: usize| {
                let q = quality(&seen, truth, |key| s.estimate(key));
                assert_eq!(q.under, 0);
                row("curve", name, done, c, s, &q)
            };
            let grown = policy(growth).is_some_and(|(first, factor)| {
                let mut top = first;
                while top < s.total() {
                    top *= factor;
                }
                top == s.total() && op & DELETE == 0
            });
            if i > 0 && (i.is_power_of_two() && i >= 1024 || grown) {
                lines.push(snapshot(&s, &truth, i));
            }
            if op & DELETE == 0 {
                s.insert(op).unwrap();
                truth[op as usize] += 1;
            } else {
                s.remove_known(op & !DELETE).unwrap();
                truth[(op & !DELETE) as usize] -= 1;
            }
            if s.width() != width || i + 1 == all.ops.len() {
                lines.push(snapshot(&s, &truth, i + 1));
            }
        }
        lines
    });
}

/// The paper's skew experiment: 100,000 keys, equal bytes at the largest and
/// at the end.
fn skew(n: usize, threads: usize) {
    let jobs: Vec<_> = (0..9).map(|i| f64::from(i) * 0.4).collect();
    parallel(&jobs, threads, |&exponent| {
        let name = format!("zipf{exponent:.1}");
        let zipf = workload::Zipf::new(workload::UNIVERSE, exponent);
        let c = config(1 << 14, 3, 7, Growth::Fixed, Mode::InsertOnly);
        let feed = |insert: &mut dyn FnMut(u64)| {
            let mut rng = Rng::new(99);
            (0..n).for_each(|_| insert(zipf.sample(&mut rng)));
        };
        let mut s = SublimeCms::new(c).unwrap();
        let mut truth = vec![0_u32; workload::UNIVERSE];
        let mut largest = 0;
        feed(&mut |key| {
            s.insert(key).unwrap();
            truth[key as usize] += 1;
            if s.total().is_multiple_of(1024) {
                largest = largest.max(s.stats().retained_bytes);
            }
        });
        let keys = Stream {
            ops: Vec::new(),
            distinct: truth.len(),
            names: None,
        };
        let q = quality(&keys, &truth, |key| s.estimate(key));
        let mut lines = vec![row("skew", &name, n, c, &s, &q)];
        let end = s.stats().retained_bytes;
        for (experiment, budget) in [("skew", end), ("skew-peak", largest.max(end))] {
            let width = budget / 12;
            let mut d = Dense::<u32>::new(width, 3, 7);
            feed(&mut |key| d.insert(key).unwrap());
            let plain = quality(&keys, &truth, |key| d.estimate(key));
            let names = [experiment, "dense-u32", name.as_str()];
            lines.push(dense_row(names, n, c, width, &plain, d.bytes(), "ok"));
        }
        lines
    });
}

/// Long streams, one at a time. Stops a run that would exceed `limit` bytes.
fn long(n: usize, limit: usize) {
    for (name, exponent) in [("zipf0.0", 0.0), ("zipf1.2", 1.2)] {
        for growth in [
            Growth::Fixed,
            Growth::Sqrt { first: 4096 },
            Growth::Linear { first: 1024 },
        ] {
            let zipf = workload::Zipf::new(1_000_000, exponent);
            let c = config(1024, 3, 7, growth, Mode::Turnstile);
            let mut s = SublimeCms::new(c).unwrap();
            let mut truth = vec![0_u32; 1_000_000];
            let mut rng = Rng::new(5);
            let mut status = "ok".to_string();
            for i in 0..n {
                let key = zipf.sample(&mut rng);
                s.insert(key).unwrap();
                truth[key as usize] += 1;
                if i % (1 << 20) == 0 && s.stats().retained_bytes > limit {
                    status = format!("cut at {i} by the memory limit");
                    break;
                }
            }
            let keys = Stream {
                ops: Vec::new(),
                distinct: truth.len(),
                names: None,
            };
            let q = quality(&keys, &truth, |key| s.estimate(key));
            let line = row("long", name, n, c, &s, &q);
            println!("{}", line.replace(",ok", &format!(",{status}")));
        }
    }
}

/// The common face of everything that is timed.
trait Table {
    fn insert(&mut self, key: u64) -> bool;
    fn remove(&mut self, key: u64) -> bool;
    fn estimate(&self, key: u64) -> u64;
}

macro_rules! table {
    ($t:ty, $remove:ident) => {
        impl Table for $t {
            #[inline]
            fn insert(&mut self, key: u64) -> bool {
                self.insert(key).is_ok()
            }
            #[inline]
            fn remove(&mut self, key: u64) -> bool {
                self.$remove(key).is_ok()
            }
            #[inline]
            fn estimate(&self, key: u64) -> u64 {
                self.estimate(key)
            }
        }
    };
}
table!(SublimeCms, remove_known);
table!(Dense<u32>, remove);
table!(Dense<u64>, remove);
table!(Scheduled, remove);

impl Table for HashMap<u64, u64> {
    fn insert(&mut self, key: u64) -> bool {
        *self.entry(key).or_insert(0) += 1;
        true
    }
    fn remove(&mut self, key: u64) -> bool {
        let count = self.get_mut(&key).unwrap();
        *count -= 1;
        if *count == 0 {
            HashMap::remove(self, &key);
        }
        true
    }
    fn estimate(&self, key: u64) -> u64 {
        self.get(&key).copied().unwrap_or(0)
    }
}

/// CPU nanoseconds per operation: updates, then queries by frequency, by
/// distinct key and for absent keys. A second copy of the table is then built
/// with a wall clock around every update.
fn time<T: Table>(make: impl Fn() -> T, updates: &[(bool, u64)], keys: &[u64]) -> String {
    let apply = |table: &mut T, (add, key): (bool, u64)| {
        let key = black_box(key);
        let ok = if add {
            table.insert(key)
        } else {
            table.remove(key)
        };
        assert!(ok);
    };
    let per = |start: Duration, n: usize| (cpu() - start).as_secs_f64() * 1e9 / n as f64;
    let mut table = make();
    let start = cpu();
    for &update in updates {
        apply(&mut table, update);
    }
    let update = per(start, updates.len());
    let start = cpu();
    for &(_, key) in updates {
        black_box(table.estimate(black_box(key)));
    }
    let frequent = per(start, updates.len());
    let rounds = (updates.len() / keys.len()).max(1);
    let start = cpu();
    for _ in 0..rounds {
        for &key in keys {
            black_box(table.estimate(black_box(key)));
        }
    }
    let distinct = per(start, rounds * keys.len());
    let start = cpu();
    for i in 0..updates.len() as u64 {
        black_box(table.estimate(black_box((1 << 50) + i)));
    }
    let absent = per(start, updates.len());

    let mut table = make();
    let mut single: Vec<u32> = Vec::with_capacity(updates.len());
    for &update in updates {
        let start = Instant::now();
        apply(&mut table, update);
        single.push(start.elapsed().as_nanos() as u32);
    }
    single.sort_unstable();
    let at = |q: f64| single[((single.len() - 1) as f64 * q) as usize];
    let max = at(1.0);
    format!(
        "{update:.2},{frequent:.2},{distinct:.2},{absent:.2},{},{},{},{max}",
        at(0.5),
        at(0.99),
        at(0.999)
    )
}

const LATENCY_HEADER: &str = "process,position,impl,workload,n,width0,growth,first,update_ns,\
query_frequent_ns,query_distinct_ns,query_absent_ns,p50_ns,p99_ns,p999_ns,max_ns,\
cpu_share,slowdown,quiet";

/// How often a disturbed measurement is repeated.
const TRIES: usize = 6;

/// One process of the interleaved comparison.
fn latency(process: u64, n: usize) {
    let mut jobs = Vec::new();
    for name in ["zipf0.0", "zipf1.2", "unique", "clustered", "fifo"] {
        for growth in [
            Growth::Fixed,
            Growth::Sqrt { first: 4096 },
            Growth::Linear { first: 1024 },
        ] {
            for table in [
                "sublime",
                "scheduled-u64",
                "dense-u32",
                "dense-u64",
                "hashmap",
            ] {
                let scheduled = table == "sublime" || table == "scheduled-u64";
                if scheduled || growth == Growth::Fixed {
                    jobs.push((name, growth, table));
                }
            }
        }
    }
    let mut judge = Judge::new();
    let mut rng = Rng::new(process + 1);
    for i in (1..jobs.len()).rev() {
        jobs.swap(i, rng.below(i as u64 + 1) as usize);
    }
    for (position, (name, growth, table)) in jobs.into_iter().enumerate() {
        let stream = stream(name, n, 7, policy(growth));
        let updates: Vec<_> = stream.resolved().collect();
        let mut keys: Vec<u64> = (0..stream.distinct as u64).map(|i| stream.key(i)).collect();
        for i in (1..keys.len()).rev() {
            keys.swap(i, rng.below(i as u64 + 1) as usize);
        }
        let width = if growth == Growth::Fixed { 16384 } else { 1024 };
        let mode = if stream.has_deletions() {
            Mode::Turnstile
        } else {
            Mode::InsertOnly
        };
        let c = config(width, 3, 7, growth, mode);
        let (line, noise) = judge.patient(TRIES, || match table {
            "sublime" => time(|| SublimeCms::new(c).unwrap(), &updates, &keys),
            "scheduled-u64" => time(|| Scheduled::new(width, 3, 7, growth), &updates, &keys),
            "dense-u32" => time(|| Dense::<u32>::new(width, 3, 7), &updates, &keys),
            "dense-u64" => time(|| Dense::<u64>::new(width, 3, 7), &updates, &keys),
            _ => time(HashMap::<u64, u64>::new, &updates, &keys),
        });
        let noise = format!(
            "{:.3},{:.3},{}",
            noise.share,
            noise.slowdown,
            u8::from(noise.quiet())
        );
        let growth = growth_name(growth);
        println!("{process},{position},{table},{name},{n},{width},{growth},{line},{noise}");
    }
}

const MEMORY_HEADER: &str = "workload,n,mode,width0,growth,first,total,width,active_bytes,\
history_bytes,scratch_bytes,retained_bytes,largest_retained,peak_live_bytes,\
dense_u32_bytes,dense_u64_bytes,scheduled_u64_bytes";

/// One run in a fresh process, so that the peak belongs to it alone.
fn memory(name: &str, n: usize, shape: usize, mode: Mode) {
    let growth = [
        Growth::Fixed,
        Growth::Sqrt { first: 4096 },
        Growth::Linear { first: 1024 },
    ][shape];
    let width = if growth == Growth::Fixed { 16384 } else { 1024 };
    let c = config(width, 3, 7, growth, mode);
    let stream = stream(name, n, 7, policy(growth));
    let base = alloc::live();
    alloc::reset_peak();
    let mut s = SublimeCms::new(c).unwrap();
    let mut largest = s.stats().retained_bytes;
    for (i, (add, key)) in stream.resolved().enumerate() {
        let before = s.width();
        let done = if add {
            s.insert(key)
        } else {
            s.remove_known(key)
        };
        done.unwrap();
        if i % 1024 == 0 || s.width() != before {
            largest = largest.max(s.stats().retained_bytes);
        }
    }
    let peak = alloc::peak() - base;
    let t = s.stats();
    let mut plain = Scheduled::new(width, 3, 7, growth);
    for (add, key) in stream.resolved() {
        let done = if add {
            plain.insert(key)
        } else {
            plain.remove(key)
        };
        done.unwrap();
    }
    let scheduled = if mode == Mode::Turnstile {
        plain.bytes()
    } else {
        t.width * 3 * 8
    };
    println!(
        "{name},{n},{mode:?},{width},{},{},{},{},{},{},{},{largest},{peak},{},{},{scheduled}",
        growth_name(growth),
        t.total,
        t.width,
        t.active_bytes,
        t.history_bytes,
        t.scratch_bytes,
        t.retained_bytes,
        t.width * 3 * 4,
        t.width * 3 * 8,
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| -> usize { args[i].replace('_', "").parse().unwrap() };
    match args.first().map(String::as_str) {
        Some("header") => println!("{HEADER}\n{LATENCY_HEADER}\n{MEMORY_HEADER}"),
        Some("accuracy") => accuracy(number(1), number(2) as u64, number(3)),
        Some("budget") => budget(number(1), number(2) as u64, number(3)),
        Some("curve") => growth_curve(number(1), number(2)),
        Some("skew") => skew(number(1), number(2)),
        Some("long") => long(number(1), number(2)),
        Some("latency") => latency(number(1) as u64, number(2)),
        Some("memory") => {
            let mode = if args[4] == "turnstile" {
                Mode::Turnstile
            } else {
                Mode::InsertOnly
            };
            memory(&args[1], number(2), number(3), mode);
        }
        _ => {
            eprintln!("see scripts/measure.py");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::repetition;

    /// The key mapping only sees `key + seed + (row + 1) * STREAM`. Where two
    /// repetitions come close there, they map the same keys to the same slots.
    #[test]
    fn repetitions_do_not_share_hashes() {
        const STREAM: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut offsets: Vec<u64> = (0..100)
            .flat_map(|index| (1..=5).map(move |row| (index, row)))
            .map(|(index, row)| repetition(index).wrapping_add(STREAM.wrapping_mul(row)))
            .collect();
        offsets.sort_unstable();
        let around = offsets[0].wrapping_sub(offsets[offsets.len() - 1]);
        let closest = offsets.windows(2).map(|pair| pair[1] - pair[0]).min();
        // Streams use fewer than 2^27 keys.
        assert!(closest.unwrap().min(around) > 1 << 32);
    }
}
