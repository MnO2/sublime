//! Expansion, contraction, atomicity and one-sidedness.

use super::oracle::{self, Rng};
use super::{logical, shape, stride, turnstile, Trio};
use crate::memory::fault;
use crate::vale::layout::Layout;
use crate::vale::Level;
use crate::{Config, Error, Growth, Mode, SublimeCms};

const GROWTHS: [Growth; 9] = [
    Growth::Fixed,
    Growth::Sqrt { first: 2 },
    Growth::Sqrt { first: 3 },
    Growth::Sqrt { first: 64 },
    Growth::Linear { first: 2 },
    Growth::Linear { first: 5 },
    Growth::Linear { first: 64 },
    Growth::Sqrt { first: u64::MAX },
    Growth::Linear {
        first: u64::MAX - 1,
    },
];

#[test]
fn rejects_bad_configurations() {
    let good = Config::default();
    let bad = [
        Config { width: 0, ..good },
        Config { width: 8, ..good },
        Config { width: 17, ..good },
        Config { width: 96, ..good },
        Config { depth: 0, ..good },
        Config { depth: 33, ..good },
        Config {
            growth: Growth::Sqrt { first: 1 },
            ..good
        },
        Config {
            growth: Growth::Linear { first: 0 },
            ..good
        },
    ];
    for config in bad {
        assert_eq!(SublimeCms::new(config).err(), Some(Error::InvalidConfig));
    }
    let huge = Config {
        width: 1 << (usize::BITS - 1),
        depth: 32,
        ..good
    };
    assert_eq!(SublimeCms::new(huge).err(), Some(Error::CapacityOverflow));
    // Valid shapes at the ends of the range.
    for (width, depth) in [(16, 1), (16, 32), (4096 / stride(64), 32)] {
        let s = SublimeCms::new(Config {
            width,
            depth,
            ..good
        })
        .unwrap();
        s.validate().unwrap();
        assert_eq!((s.width(), s.total(), s.estimate(3)), (width, 0, 0));
    }
}

#[test]
fn thresholds_are_exact_for_every_policy() {
    for growth in GROWTHS.into_iter().step_by(stride(3)) {
        for depth in [1, 3, 5, 32].into_iter().step_by(stride(3)) {
            let mut t = Trio::new(turnstile(16, depth, growth));
            let policy = shape(t.sketch.config()).policy;
            let peak = 300 / stride(10) as u64;
            let mut keys = Vec::new();
            for i in 0..peak {
                let key = i * i % 23;
                let before = t.sketch.width();
                t.insert(key);
                keys.push(key);
                let level = (t.sketch.width() / 16).trailing_zeros() as usize;
                assert!(u128::from(t.sketch.total()) <= oracle::top(policy, level));
                if before != t.sketch.width() {
                    let crossed = oracle::top(policy, level - 1);
                    assert_eq!(u128::from(t.sketch.total()), crossed + 1);
                    t.check();
                    // Hover around the threshold: no ping-pong.
                    let wide = t.sketch.width();
                    t.remove(key);
                    assert_eq!(t.sketch.width(), wide);
                    t.insert(key);
                    assert_eq!(t.sketch.width(), wide);
                }
            }
            t.check();
            while let Some(key) = keys.pop() {
                let before = t.sketch.width();
                t.remove(key);
                if before != t.sketch.width() {
                    t.check();
                    if t.sketch.total() > 0 {
                        assert_eq!(before, 2 * t.sketch.width());
                        t.insert(key);
                        assert_eq!(before, 2 * t.sketch.width());
                        t.remove(key);
                    }
                }
            }
            assert_eq!(
                logical(&t.sketch),
                logical(&Trio::new(t.sketch.config()).sketch)
            );
        }
    }
}

#[test]
fn worked_threshold_example() {
    let mut t = Trio::new(turnstile(16, 3, Growth::Sqrt { first: 64 }));
    let mut widths = Vec::new();
    for i in 0..257 {
        t.insert(i % 40);
        widths.push(t.sketch.width());
    }
    assert_eq!(
        [widths[63], widths[64], widths[255], widths[256]],
        [16, 32, 32, 64]
    );
    for i in (0..257).rev() {
        t.remove(i % 40);
        let expected = match i {
            0 => 16,
            1..=31 => 16,
            32..=159 => 32,
            _ => 64,
        };
        assert_eq!(t.sketch.width(), expected, "{i} left");
    }
}

/// Every legal sequence of up to eight updates over three keys.
#[test]
fn exhaustive_small_histories() {
    fn visit(t: &Trio, keys: [u64; 3], left: usize, visited: &mut u64) {
        *visited += 1;
        t.check();
        if left == 0 {
            return;
        }
        for key in keys {
            let mut next = t.clone();
            next.insert(key);
            visit(&next, keys, left - 1, visited);
            if t.count(key) > 0 {
                let mut next = t.clone();
                next.remove(key);
                visit(&next, keys, left - 1, visited);
            }
        }
    }
    // Number of prefixes of length at most eight, counted separately by
    // dynamic programming over the multiset of retained keys.
    let (steps, expected) = if cfg!(miri) { (2, 16) } else { (8, 174_766) };
    // Keys 0 and `twin` collide at width 16 in row 0 and separate later.
    let at = |key, width| oracle::slot(key, 7, 0, width);
    let twin = (1..)
        .find(|&k| at(k, 16) == at(0, 16) && at(k, 32) != at(0, 32))
        .unwrap();
    for growth in [
        Growth::Linear { first: 2 },
        Growth::Sqrt { first: 2 },
        Growth::Fixed,
    ] {
        let mut visited = 0;
        let t = Trio::new(turnstile(16, 1, growth));
        visit(&t, [0, twin, 5], steps, &mut visited);
        assert_eq!(visited, expected);
    }
}

#[test]
fn deleting_every_occurrence_can_leave_collisions_only() {
    let at = |key, width| oracle::slot(key, 7, 0, width);
    let twin = (1..)
        .find(|&k| at(k, 16) == at(0, 16) && at(k, 32) != at(0, 32))
        .unwrap();
    let mut t = Trio::new(turnstile(16, 1, Growth::Linear { first: 4 }));
    for key in [0, 0, twin, twin, 0] {
        t.insert(key);
    }
    assert_eq!(t.sketch.width(), 32);
    // Old collisions were copied; the newest insertion was not.
    assert_eq!((t.sketch.estimate(0), t.sketch.estimate(twin)), (5, 4));
    t.remove(twin);
    t.remove(twin);
    assert_eq!((t.sketch.estimate(0), t.sketch.estimate(twin)), (5, 2));
    t.check();
    for _ in 0..3 {
        t.remove(0);
    }
    assert_eq!(t.sketch.estimate(twin), 0);
}

#[test]
fn random_churn_matches_both_models() {
    for seed in (0..12).step_by(stride(12)) {
        for (i, growth) in GROWTHS.into_iter().enumerate() {
            let depth = [1, 3, 5, 32][(seed as usize + i) % 4];
            let mut rng = Rng::new(seed * 31 + i as u64);
            let mut t = Trio::new(Config {
                seed: rng.next(),
                ..turnstile(16, depth, growth)
            });
            for step in (0..3000).step_by(stride(100)) {
                // Alternate between net growth and net decline.
                let grow = if step / 500 % 2 == 0 { 7 } else { 3 };
                let key = rng.below(40) * rng.below(3);
                if rng.below(10) < grow {
                    t.insert(key);
                } else {
                    t.remove(key);
                }
                if step % 97 == 0 {
                    t.check();
                }
            }
            t.check();
        }
    }
}

#[test]
fn insert_only_drops_superseded_levels() {
    let mut t = Trio::new(Config {
        mode: Mode::InsertOnly,
        ..turnstile(16, 3, Growth::Linear { first: 20 })
    });
    for i in 0..2000 / stride(10) as u64 {
        t.insert(i % 77);
        assert!(t.sketch.history.is_empty());
        if i % 64 == 0 {
            t.check();
        }
    }
    let before = logical(&t.sketch);
    assert_eq!(t.sketch.remove_known(1), Err(Error::DeleteDisabled));
    assert_eq!(logical(&t.sketch), before);
}

#[test]
fn rejected_deletions_change_nothing() {
    let mut s = SublimeCms::new(turnstile(16, 3, Growth::Linear { first: 4 })).unwrap();
    assert_eq!(s.remove_known(1), Err(Error::Underflow));
    // With a single item left, a wrong key must not reset the sketch.
    s.insert(0).unwrap();
    let before = logical(&s);
    let absent = (1..).find(|&k| s.estimate(k) == 0).unwrap();
    assert_eq!(s.remove_known(absent), Err(Error::Underflow));
    assert_eq!(logical(&s), before);
    for key in 1..5 {
        s.insert(key).unwrap();
    }
    let before = logical(&s);
    let absent = (100..).find(|&k| s.estimate(k) == 0).unwrap();
    assert_eq!(s.remove_known(absent), Err(Error::Underflow));
    assert_eq!(logical(&s), before);

    // A single item in a table that is wider than at first, or repacked.
    let mut wide = SublimeCms::new(turnstile(16, 3, Growth::Linear { first: 2 })).unwrap();
    (0..3).for_each(|key| wide.insert(key).unwrap());
    (1..3).for_each(|key| wide.remove_known(key).unwrap());
    assert_eq!((wide.total(), wide.width()), (1, 32));
    let mut repacked = SublimeCms::new(turnstile(1024, 3, Growth::Fixed)).unwrap();
    repacked.insert(0).unwrap();
    repacked.retune().unwrap();
    assert_ne!(repacked.active.layout(), Layout::DEFAULT);
    for mut s in [wide, repacked] {
        let before = logical(&s);
        let absent = (1..).find(|&k| s.estimate(k) == 0).unwrap();
        assert_eq!(s.remove_known(absent), Err(Error::Underflow));
        assert_eq!(logical(&s), before);
        s.remove_known(0).unwrap();
        assert_eq!(everything(&s), everything(&fresh(&s)));
    }
}

/// All state, encoding and bookkeeping included.
fn everything(s: &SublimeCms) -> String {
    let thresholds = (s.level, s.grow_above, s.contract_below);
    let counts = (s.total, s.inserted, &s.events, &s.tuner);
    format!(
        "{thresholds:?} {counts:?} {:?} {:?} {:?}",
        s.stats(),
        s.active,
        s.history
    )
}

fn fresh(s: &SublimeCms) -> SublimeCms {
    SublimeCms::new(s.config()).unwrap()
}

/// A sketch that runs empty again and again must not pay for its whole width
/// each time.
#[test]
fn dropping_the_last_item_does_not_rewrite_the_table() {
    let mut s = SublimeCms::new(turnstile(1024, 2, Growth::Fixed)).unwrap();
    s.insert(1).unwrap();
    // A stray value away from the item shows whether anything else is written.
    let stray = (s.slots(1).as_slice()[1] + 512) % 1024;
    let old = s.active.clone();
    s.active = Level::from_fn(1024, 2, Layout::DEFAULT, |row, slot| {
        old.get(row, slot).unwrap() + u64::from((row, slot) == (1, stray))
    });
    s.remove_known(1).unwrap();
    assert_eq!((s.total(), s.estimate(1)), (0, 0));
    assert_eq!(s.active.get(1, stray), Ok(1));
}

#[test]
fn dropping_the_last_item_forgets_tails() {
    let width = 4096;
    let mut s = SublimeCms::new(turnstile(width, 1, Growth::Fixed)).unwrap();
    // Enough large counters in one chunk to need a tail, but too few updates
    // for tuning to change the layout.
    let mut taken = [false; 64];
    let keys: Vec<u64> = (0..)
        .filter(|&key| {
            let slot = s.slots(key).as_slice()[0];
            slot < 64 && !std::mem::replace(&mut taken[slot], true)
        })
        .take(40)
        .collect();
    let each = 1 << Layout::DEFAULT.stub_bits();
    for _ in 0..each {
        keys.iter().for_each(|&key| s.insert(key).unwrap());
    }
    assert_eq!(s.stats().tail_chunks, 1);
    for _ in 0..each {
        keys.iter().for_each(|&key| s.remove_known(key).unwrap());
    }
    s.validate().unwrap();
    assert_eq!(everything(&s), everything(&fresh(&s)));
}

/// Adds one to a single counter.
fn bump(level: &mut Level) {
    let old = level.clone();
    *level = Level::from_fn(old.width(), old.depth(), old.layout(), |row, slot| {
        old.get(row, slot).unwrap() + u64::from((row, slot) == (1, 5))
    });
}

#[test]
fn validate_detects_corruption() {
    let mut good = SublimeCms::new(turnstile(16, 2, Growth::Linear { first: 8 })).unwrap();
    for i in 0..40 {
        good.insert(i % 11).unwrap();
    }
    good.validate().unwrap();
    assert_eq!((good.level, good.history.len()), (3, 3));
    type Damage = fn(&mut SublimeCms);
    let broken: [(&str, Damage); 15] = [
        ("items without counters", |s| {
            s.total += 1;
            s.inserted += 1
        }),
        ("fewer insertions than items", |s| s.inserted = s.total - 1),
        ("counter above the insertions", |s| {
            s.active = Level::from_fn(128, 2, Layout::DEFAULT, |_, _| 41)
        }),
        ("one unit too many", |s| bump(&mut s.active)),
        ("one unit too many in a parent", |s| bump(&mut s.history[1])),
        ("level", |s| s.level -= 1),
        ("absurd level", |s| s.level = 1000),
        ("upper threshold", |s| s.grow_above += 1),
        ("lower threshold", |s| s.contract_below += 1),
        ("missing parent", |s| {
            s.history.pop();
        }),
        ("parents out of order", |s| s.history.swap(0, 1)),
        ("parent above its descendants", |s| {
            s.history[2] = Level::from_fn(64, 2, Layout::DEFAULT, |_, _| 30)
        }),
        ("inner parent above its descendants", |s| {
            s.history[0] = Level::from_fn(16, 2, Layout::DEFAULT, |_, _| 39)
        }),
        ("history in insert-only mode", |s| {
            s.config.mode = Mode::InsertOnly
        }),
        ("configuration", |s| s.config.depth = 0),
    ];
    for (name, damage) in broken {
        let mut s = good.clone();
        damage(&mut s);
        assert!(s.validate().is_err(), "{name}");
    }
    // Expansions copy counters, so rows of insert-only sketches add up to more
    // than the items, but still to a known number.
    for (growth, width) in [
        (Growth::Fixed, 16),
        (Growth::Linear { first: 8 }, 128),
        (Growth::Sqrt { first: 3 }, 64),
    ] {
        let mut s = SublimeCms::new(Config {
            mode: Mode::InsertOnly,
            ..turnstile(16, 2, growth)
        })
        .unwrap();
        for i in 0..40 {
            s.insert(i % 11).unwrap();
            s.validate().unwrap();
        }
        assert_eq!(s.width(), width);
        bump(&mut s.active);
        assert_eq!(s.validate(), Err(Error::Invariant), "{growth:?}");
    }
    // One key fills a counter and the copy it left behind. Moving the copy
    // over keeps every sum but exceeds the number of insertions.
    let mut s = SublimeCms::new(turnstile(16, 1, Growth::Linear { first: 32 })).unwrap();
    (0..40).for_each(|_| s.insert(0).unwrap());
    let cells = &logical(&s).levels[1][0];
    let both = cells.iter().sum::<u64>();
    assert_eq!((s.width(), both), (32, 72));
    let hot = cells.iter().position(|&cell| cell == 40).unwrap();
    s.active = Level::from_fn(32, 1, Layout::DEFAULT, |_, slot| {
        both * u64::from(slot == hot)
    });
    assert_eq!(s.validate(), Err(Error::Invariant));
    // An empty sketch must be entirely empty.
    let mut s = SublimeCms::new(turnstile(16, 2, Growth::Fixed)).unwrap();
    s.active = Level::from_fn(16, 2, Layout::DEFAULT, |_, slot| u64::from(slot == 3));
    assert!(s.validate().is_err());
}

/// Deleting keys that were never inserted voids accuracy, never safety.
#[test]
fn illegal_deletions_stay_contained() {
    for seed in (0..50).step_by(stride(25)) {
        let mut rng = Rng::new(seed);
        let mut s = SublimeCms::new(turnstile(16, 2, Growth::Linear { first: 8 })).unwrap();
        for _ in 0..600 / stride(30) {
            let key = rng.below(200);
            let before = logical(&s);
            let result = if rng.below(2) == 0 {
                s.insert(key)
            } else {
                s.remove_known(key)
            };
            if result.is_err() {
                assert_eq!(logical(&s), before);
            }
            // The table is blamed only if it shows, whatever the key.
            if result == Err(Error::WrongDeletion) {
                assert_eq!(s.validate(), Err(Error::Invariant));
            }
            let _ = (s.estimate(key), s.validate());
        }
        s.clear().unwrap();
        s.validate().unwrap();
    }
}

/// Twenty keys in a table of 16 counters and one more that doubled it. No
/// other key shares the counter of key 0, which comes first.
fn just_expanded() -> (SublimeCms, Vec<u64>) {
    let at = |key| oracle::slot(key, 7, 0, 16);
    let mut s = SublimeCms::new(turnstile(16, 1, Growth::Linear { first: 20 })).unwrap();
    let keys: Vec<u64> = (0..)
        .filter(|&key| key == 0 || at(key) != at(0))
        .take(21)
        .collect();
    keys.iter().for_each(|&key| s.insert(key).unwrap());
    assert_eq!(s.width(), 32);
    (s, keys)
}

/// Removes the newest keys until the next deletion has to contract the table.
fn shrink(s: &mut SublimeCms, keys: &mut Vec<u64>) {
    while s.total() > 10 {
        s.remove_known(keys.pop().unwrap()).unwrap();
    }
    assert_eq!(s.width(), 32);
}

/// A key that `just_expanded` does not insert. In the wide table it shares the
/// counter of key 0, or the copy of that counter in the other half.
fn stranger(copy: bool) -> u64 {
    let at = |key| oracle::slot(key, 7, 0, 32);
    let wanted = at(0) ^ if copy { 16 } else { 0 };
    (1000..).find(|&key| at(key) == wanted).unwrap()
}

/// A wrong deletion can make contractions impossible. The deletions after it
/// must not claim that their own keys are absent.
#[test]
fn damage_is_not_blamed_on_the_key_at_hand() {
    let (mut s, mut keys) = just_expanded();
    // Both copies of the only item in a counter are taken away.
    for copy in [false, true] {
        s.remove_known(stranger(copy)).unwrap();
    }
    shrink(&mut s, &mut keys);
    assert_eq!(s.validate(), Err(Error::Invariant));
    let before = logical(&s);
    for &key in &keys[1..] {
        assert_eq!(s.remove_known(key), Err(Error::WrongDeletion));
        assert_eq!(logical(&s), before);
    }
    // Everything that needs no contraction goes on.
    s.insert(keys[1]).unwrap();
    s.remove_known(keys[1]).unwrap();
    assert_eq!(s.remove_known(keys[1]), Err(Error::WrongDeletion));
    s.clear().unwrap();
    s.insert(5).unwrap();
    s.remove_known(5).unwrap();
    s.validate().unwrap();
}

/// Without damage, a contraction is only refused because of the key.
#[test]
fn contractions_refuse_absent_keys() {
    for reinserted in [false, true] {
        let (mut s, mut keys) = just_expanded();
        // The copy that the expansion made of key 0 stays behind. An item next
        // to it survives the merge, so that only the wide counter tells.
        if reinserted {
            s.insert(stranger(true)).unwrap();
        }
        s.remove_known(0).unwrap();
        shrink(&mut s, &mut keys);
        s.validate().unwrap();
        let absent = stranger(!reinserted);
        assert_eq!(s.estimate(absent), u64::from(!reinserted));
        let before = logical(&s);
        assert_eq!(s.remove_known(absent), Err(Error::Underflow));
        assert_eq!(logical(&s), before);
        s.remove_known(keys[1]).unwrap();
        assert_eq!(s.width(), 16);
        s.validate().unwrap();
    }
}

/// Every row adds up to the total even after wrong deletions, so nothing can
/// be left of an empty sketch.
#[test]
fn wrong_deletions_leave_nothing_in_an_empty_sketch() {
    let (mut emptied, mut wrong) = (0, 0);
    for seed in (0..60).step_by(stride(20)) {
        let growth = [
            Growth::Fixed,
            Growth::Linear { first: 8 },
            Growth::Sqrt { first: 8 },
        ][seed as usize % 3];
        let mut rng = Rng::new(seed);
        let mut s = SublimeCms::new(turnstile(16, 1 + seed as usize % 2, growth)).unwrap();
        for _ in 0..1 + rng.below(60) {
            s.insert(rng.below(1000)).unwrap();
        }
        // Only keys that were never inserted. Some may be refused.
        for key in (1000..20_000).step_by(stride(20)) {
            if s.total() > 0 && s.estimate(key) > 0 {
                wrong += usize::from(s.remove_known(key).is_ok());
            }
        }
        if s.total() == 0 {
            assert_eq!(everything(&s), everything(&fresh(&s)));
            emptied += 1;
        }
    }
    assert!(
        cfg!(miri) || (emptied > 20 && wrong > 500),
        "{emptied} {wrong}"
    );
}

#[test]
fn epoch_budget_is_enforced_and_reset() {
    let mut s = SublimeCms::new(turnstile(16, 3, Growth::Fixed)).unwrap();
    s.insert(1).unwrap();
    s.insert(1).unwrap();
    s.inserted = u64::MAX - 1;
    s.insert(1).unwrap();
    let before = logical(&s);
    assert_eq!(s.insert(1), Err(Error::CountOverflow));
    assert_eq!(logical(&s), before);
    for _ in 0..3 {
        s.remove_known(1).unwrap();
    }
    assert_eq!((s.total(), s.inserted), (0, 0));
    s.insert(1).unwrap();
    s.clear().unwrap();
    assert_eq!((s.total(), s.inserted), (0, 0));
}

/// Fails each allocation of an operation in turn. Every failure must leave
/// the logical state alone, and the retry must match an undisturbed run.
#[test]
fn allocation_failures_are_atomic() {
    let mut failures = 0;
    let rounds = 100 / stride(12) as u64;
    for growth in [Growth::Linear { first: 3 }, Growth::Sqrt { first: 8 }] {
        let mut t = Trio::new(turnstile(16, 3, growth));
        let mut faulty = |t: &mut Trio, op: &dyn Fn(&mut SublimeCms) -> Result<(), Error>| {
            for allowed in 0.. {
                let before = logical(&t.sketch);
                let mut trial = t.sketch.clone();
                match fault::after(allowed, || op(&mut trial)) {
                    Ok(()) => break,
                    Err(error) => {
                        assert_eq!(error, Error::Allocation);
                        assert_eq!(logical(&trial), before);
                        trial.validate().unwrap();
                        op(&mut trial).unwrap();
                        let mut calm = t.sketch.clone();
                        op(&mut calm).unwrap();
                        assert_eq!(logical(&trial), logical(&calm));
                        failures += 1;
                    }
                }
            }
        };
        for i in 0..rounds {
            faulty(&mut t, &|s| s.insert(i % 9));
            t.insert(i % 9);
        }
        for i in (0..rounds).rev() {
            faulty(&mut t, &|s| s.remove_known(i % 9));
            t.remove(i % 9);
        }
        for i in 0..50 {
            t.insert(i);
        }
        faulty(&mut t, &|s| s.clear());
    }
    assert!(cfg!(miri) || failures > 20, "{failures}");
    assert_eq!(
        fault::after(0, || SublimeCms::new(Config::default())).err(),
        Some(Error::Allocation)
    );
}

#[test]
fn sketches_can_cross_and_be_shared_between_threads() {
    fn check<T: Send + Sync>() {}
    check::<SublimeCms>();
    check::<Error>();
}
