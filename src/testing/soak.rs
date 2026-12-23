//! Long mixed runs with automatic shrinking. A failing trace is minimised and
//! saved to `tests/regressions`, which `saved_regressions_pass` replays.

use super::oracle::{slot, Rng};
use super::{logical, shape, turnstile};
use crate::testing::oracle::Dense;
use crate::vale::layout::Layout;
use crate::{Config, Error, Growth, Mode, SublimeCms};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Insert(u64),
    /// Skipped when the key is absent, so every subsequence is legal.
    Remove(u64),
    Query(u64),
    Clear,
    Retune,
    /// Forces a chunk layout: counters and stub bits.
    Layout(usize, usize),
}

impl std::fmt::Display for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Op::Insert(key) => write!(f, "+ {key}"),
            Op::Remove(key) => write!(f, "- {key}"),
            Op::Query(key) => write!(f, "? {key}"),
            Op::Clear => write!(f, "clear"),
            Op::Retune => write!(f, "retune"),
            Op::Layout(counters, stub) => write!(f, "layout {counters} {stub}"),
        }
    }
}

impl FromStr for Op {
    type Err = String;

    fn from_str(line: &str) -> Result<Self, String> {
        let mut words = line.split_whitespace();
        let name = words.next().ok_or("empty line")?;
        let numbers: Vec<u64> = words.map_while(|w| w.parse().ok()).collect();
        match (name, numbers.as_slice()) {
            ("+", &[key]) => Ok(Op::Insert(key)),
            ("-", &[key]) => Ok(Op::Remove(key)),
            ("?", &[key]) => Ok(Op::Query(key)),
            ("clear", []) => Ok(Op::Clear),
            ("retune", []) => Ok(Op::Retune),
            ("layout", &[c, s]) => Ok(Op::Layout(c as usize, s as usize)),
            _ => Err(format!("bad operation {line:?}")),
        }
    }
}

struct Failure {
    step: usize,
    reason: String,
    /// Live counters of the product and of the model.
    product: Vec<Vec<u64>>,
    model: Vec<Vec<u64>>,
}

struct Run {
    sketch: SublimeCms,
    dense: Dense,
    truth: BTreeMap<u64, u64>,
    seen: Seen,
}

/// What a run exercised.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    expansions: usize,
    contractions: usize,
    /// Times the sketch became empty again.
    resets: usize,
    levels: usize,
    tail_chunks: usize,
}

impl Seen {
    fn note(&mut self, before: (usize, u64), sketch: &SublimeCms) {
        let (width, total) = before;
        self.expansions += usize::from(sketch.width() > width);
        self.contractions += usize::from(sketch.width() < width);
        self.resets += usize::from(sketch.total() == 0 && total > 0);
        self.levels = self.levels.max(sketch.history.len() + 1);
        self.tail_chunks = self.tail_chunks.max(sketch.active.tail_chunks());
    }

    fn join(self, other: Self) -> Self {
        Self {
            expansions: self.expansions + other.expansions,
            contractions: self.contractions + other.contractions,
            resets: self.resets + other.resets,
            levels: self.levels.max(other.levels),
            tail_chunks: self.tail_chunks.max(other.tail_chunks),
        }
    }
}

impl Run {
    fn apply(&mut self, op: Op) -> Result<(), String> {
        let config = self.sketch.config();
        let done = match op {
            Op::Insert(key) => {
                self.dense.insert(key);
                *self.truth.entry(key).or_default() += 1;
                self.sketch.insert(key)
            }
            Op::Remove(key) if config.mode == Mode::InsertOnly => {
                match self.sketch.remove_known(key) {
                    Err(Error::DeleteDisabled) => Ok(()),
                    other => return Err(format!("removal without history: {other:?}")),
                }
            }
            Op::Remove(key) => match self.truth.get_mut(&key) {
                None => Ok(()),
                Some(count) => {
                    *count -= 1;
                    if *count == 0 {
                        self.truth.remove(&key);
                    }
                    self.dense.remove(key);
                    self.sketch.remove_known(key)
                }
            },
            Op::Query(_) => Ok(()),
            Op::Clear => {
                self.dense = Dense::new(shape(config));
                self.truth.clear();
                self.sketch.clear()
            }
            Op::Retune => self.sketch.retune(),
            Op::Layout(counters, stub) => Layout::new(counters, stub)
                .and_then(|layout| self.sketch.active.repacked(layout))
                .map(|level| self.sketch.active = level),
        };
        done.map_err(|error| format!("{op} returned {error:?}"))?;
        if let Op::Insert(key) | Op::Remove(key) | Op::Query(key) = op {
            self.compare(key)?;
        }
        Ok(())
    }

    fn compare(&self, key: u64) -> Result<(), String> {
        let (got, want) = (self.sketch.estimate(key), self.dense.estimate(key));
        let truth = self.truth.get(&key).copied().unwrap_or(0);
        if got != want || got < truth {
            return Err(format!("key {key}: {got}, model {want}, truth {truth}"));
        }
        Ok(())
    }

    /// Every counter of every level, and every present key.
    fn compare_all(&self) -> Result<(), String> {
        let checked = self.sketch.validate();
        checked.map_err(|error| format!("validate returned {error:?}"))?;
        let state = logical(&self.sketch);
        let kept = self.dense.levels.iter().filter(|level| !level.is_empty());
        if state.total != self.dense.total
            || state.width != self.dense.width
            || !state.levels.iter().eq(kept)
        {
            return Err("counters differ from the model".into());
        }
        self.truth.keys().try_for_each(|&key| self.compare(key))
    }
}

/// Runs `ops`, comparing everything each `every` steps, at each change of the
/// width and at the end. Panics of the product count as failures.
fn run(config: Config, ops: &[Op], every: usize) -> Result<Run, Failure> {
    let mut run = Run {
        sketch: SublimeCms::new(config).unwrap(),
        dense: Dense::new(shape(config)),
        truth: BTreeMap::new(),
        seen: Seen::default(),
    };
    for (step, &op) in ops.iter().enumerate() {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let (width, total) = (run.sketch.width(), run.sketch.total());
            run.apply(op)?;
            run.seen.note((width, total), &run.sketch);
            let full = (step + 1) % every == 0 || step + 1 == ops.len();
            if full || run.sketch.width() != width {
                run.compare_all()?;
            }
            Ok(())
        }));
        let reason = match result {
            Ok(Ok(())) => continue,
            Ok(Err(reason)) => reason,
            Err(_) => "panic".into(),
        };
        let last = |mut levels: Vec<Vec<Vec<u64>>>| levels.pop().unwrap_or_default();
        let product = catch_unwind(AssertUnwindSafe(|| last(logical(&run.sketch).levels)));
        return Err(Failure {
            step,
            reason,
            product: product.unwrap_or_default(),
            model: last(run.dense.levels),
        });
    }
    Ok(run)
}

/// Removes ever smaller pieces while `fails` still holds, up to `budget`
/// attempts. The result is not guaranteed to be the shortest trace.
fn shrink(mut ops: Vec<Op>, mut budget: usize, fails: impl Fn(&[Op]) -> bool) -> Vec<Op> {
    let mut piece = ops.len().div_ceil(2);
    while piece > 0 && budget > 0 {
        let (mut at, mut removed) = (0, false);
        while at < ops.len() && budget > 0 {
            let end = (at + piece).min(ops.len());
            let shorter = [&ops[..at], &ops[end..]].concat();
            budget -= 1;
            if fails(&shorter) {
                ops = shorter;
                removed = true;
            } else {
                at = end;
            }
        }
        if !removed || piece > 1 {
            piece /= 2;
        }
    }
    ops
}

fn growth_text(growth: Growth) -> String {
    match growth {
        Growth::Fixed => "fixed 0".into(),
        Growth::Sqrt { first } => format!("sqrt {first}"),
        Growth::Linear { first } => format!("linear {first}"),
    }
}

fn render(config: Config, original: (usize, usize), ops: &[Op], failure: &Failure) -> String {
    let mut text = String::new();
    let Config {
        width, depth, seed, ..
    } = config;
    let mode = match config.mode {
        Mode::Turnstile => "turnstile",
        Mode::InsertOnly => "insert-only",
    };
    let growth = growth_text(config.growth);
    let (steps, step) = original;
    writeln!(text, "# {}", failure.reason).unwrap();
    writeln!(text, "# shrunk from a prefix of {step} of {steps} steps").unwrap();
    for (name, rows) in [("product", &failure.product), ("model", &failure.model)] {
        for row in rows {
            writeln!(text, "# {name} {row:?}").unwrap();
        }
    }
    writeln!(text, "config {width} {depth} {seed} {growth} {mode}").unwrap();
    for op in ops {
        writeln!(text, "{op}").unwrap();
    }
    text
}

fn parse(text: &str) -> Result<(Config, Vec<Op>), String> {
    let mut lines = text.lines().filter(|line| !line.starts_with('#'));
    let head: Vec<_> = lines.next().ok_or("no config")?.split(' ').collect();
    let &["config", width, depth, seed, growth, first, mode] = head.as_slice() else {
        return Err(format!("bad config {head:?}"));
    };
    let number = |text: &str| text.parse::<u64>().map_err(|error| error.to_string());
    let first = number(first)?;
    let config = Config {
        width: number(width)? as usize,
        depth: number(depth)? as usize,
        seed: number(seed)?,
        growth: match growth {
            "fixed" => Growth::Fixed,
            "sqrt" => Growth::Sqrt { first },
            "linear" => Growth::Linear { first },
            _ => return Err(format!("bad growth {growth}")),
        },
        mode: match mode {
            "turnstile" => Mode::Turnstile,
            "insert-only" => Mode::InsertOnly,
            _ => return Err(format!("bad mode {mode}")),
        },
    };
    Ok((config, lines.map(str::parse).collect::<Result<_, _>>()?))
}

fn regressions() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/regressions")
}

fn random_config(seed: u64) -> Config {
    let first = [2, 3, 40, 256, 1000][(seed / 8 % 5) as usize];
    Config {
        mode: if seed % 8 == 7 {
            Mode::InsertOnly
        } else {
            Mode::Turnstile
        },
        seed: seed.wrapping_mul(0x9e37_79b9),
        ..turnstile(
            [16, 32, 64, 256][(seed / 2 % 4) as usize],
            [1, 3, 5][(seed % 3) as usize],
            match seed % 4 {
                0 => Growth::Fixed,
                1 | 3 => Growth::Sqrt { first },
                _ => Growth::Linear {
                    first: first.max(100),
                },
            },
        )
    }
}

/// Phases of net growth and net removal over changing sets of keys.
fn random_ops(config: Config, seed: u64, steps: usize) -> Vec<Op> {
    let mut rng = Rng::new(seed ^ 0x50a4);
    // Keys that share the first 64 cells of row 0, so tails become likely.
    let crowded: Vec<u64> = (0..)
        .filter(|&key| slot(key, config.seed, 0, 1 << 20) % config.width < 16)
        .take(64)
        .collect();
    let mut ops = Vec::with_capacity(steps);
    let mut present: Vec<u64> = Vec::new();
    let (mut up, mut universe, mut kind) = (9, 1 << 20, 0);
    for step in 0..steps {
        // Empty sketches are cheap to cover, so do not linger there.
        if present.is_empty() && up < 6 {
            up = 6 + rng.below(4);
        }
        if step % 2500 == 0 {
            up = [10, 9, 7, 5, 2, 0][rng.below(6) as usize];
            universe = 1 << rng.below(24);
            kind = rng.below(4);
        }
        ops.push(match rng.below(20_000) {
            0 => {
                present.clear();
                Op::Clear
            }
            1..=5 => Op::Retune,
            6..=10 => {
                let stub = 1 + rng.below(12) as usize;
                let counters = 1 + rng.below(Layout::max_counters(stub) as u64) as usize;
                Op::Layout(counters, stub)
            }
            // The densest layout for a stub leaves so little room that chunks
            // get tails, which the tuner otherwise avoids.
            11..=40 => {
                let stub = 1 + rng.below(6) as usize;
                Op::Layout(Layout::max_counters(stub), stub)
            }
            41..=2000 => Op::Query(rng.below(universe)),
            _ if rng.below(10) < up || present.is_empty() => {
                let key = match kind {
                    0 => rng.below(universe),
                    1 => rng.below(universe).min(rng.below(universe)) / (1 + rng.below(64)),
                    2 => crowded[rng.below(64) as usize],
                    _ => rng.below(3),
                };
                present.push(key);
                Op::Insert(key)
            }
            _ => {
                let at = rng.below(present.len() as u64) as usize;
                Op::Remove(present.swap_remove(at))
            }
        });
    }
    ops
}

fn soak(seed: u64, steps: usize) -> Seen {
    let config = random_config(seed);
    let ops = random_ops(config, seed, steps);
    let failure = match run(config, &ops, 10_000) {
        Ok(run) => return run.seen,
        Err(failure) => failure,
    };
    let step = failure.step + 1;
    let fails = |ops: &[Op]| run(config, ops, usize::MAX).is_err();
    let prefix = ops[..step].to_vec();
    // A structural error may only be visible to the periodic full comparison.
    let short = if fails(&prefix) {
        shrink(prefix, 3000, fails)
    } else {
        prefix
    };
    let last = run(config, &short, usize::MAX).err().unwrap_or(failure);
    let text = render(config, (steps, step), &short, &last);
    let path = regressions().join(format!("soak-{seed}.txt"));
    std::fs::create_dir_all(regressions()).unwrap();
    std::fs::write(&path, text).unwrap();
    panic!("seed {seed}: {} ({})", last.reason, path.display());
}

#[test]
#[cfg_attr(miri, ignore = "needs 96,000 operations")]
fn short_soak() {
    let runs = (0..16).map(|seed| soak(seed, 6000));
    let seen = runs.fold(Seen::default(), Seen::join);
    let events = [seen.expansions, seen.contractions, seen.resets];
    assert!(events.iter().all(|&count| count >= 10), "{seen:?}");
    assert!(seen.levels >= 5 && seen.tail_chunks >= 5, "{seen:?}");
}

/// 100 seeds of 100,000 operations, four at a time. `scripts/soak.sh`.
#[test]
#[ignore = "run by scripts/soak.sh"]
fn full_soak() {
    let seen = std::thread::scope(|scope| {
        let part = |i| move || (i..100).step_by(4).map(|seed| soak(seed, 100_000));
        let parts: Vec<_> = (0..4)
            .map(|i| scope.spawn(move || part(i)().fold(Seen::default(), Seen::join)))
            .collect();
        let parts = parts.into_iter().map(|part| part.join().unwrap());
        parts.fold(Seen::default(), Seen::join)
    });
    println!("100 seeds, 100000 operations each: {seen:?}");
}

#[test]
fn saved_regressions_pass() {
    let Ok(entries) = std::fs::read_dir(regressions()) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "txt") {
            let (config, ops) = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            if let Err(failure) = run(config, &ops, 1) {
                panic!("{}: {}", path.display(), failure.reason);
            }
        }
    }
}

#[test]
fn shrinking_keeps_only_what_matters() {
    let config = random_config(3);
    let ops = random_ops(config, 3, 4000);
    // Fails when some key is inserted three times without a clear in between.
    let fails = |ops: &[Op]| {
        let mut counts = BTreeMap::new();
        ops.iter().any(|op| match op {
            Op::Insert(key) => {
                *counts.entry(*key).or_insert(0) += 1;
                counts[key] == 3
            }
            Op::Clear => {
                counts.clear();
                false
            }
            _ => false,
        })
    };
    assert!(fails(&ops));
    let short = shrink(ops, 3000, fails);
    assert!(matches!(short[..], [Op::Insert(a), Op::Insert(b), Op::Insert(c)] if a == b && b == c));
    let failure = Failure {
        step: 2,
        reason: "example".into(),
        product: vec![vec![3]],
        model: vec![vec![2]],
    };
    let text = render(config, (4000, 9), &short, &failure);
    assert_eq!(parse(&text), Ok((config, short)));
}
