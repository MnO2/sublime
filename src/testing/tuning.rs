//! Layout changes at the level of the whole sketch.

use super::oracle::{slot, Rng};
use super::{logical, stride, turnstile, Trio};
use crate::memory::fault;
use crate::vale::layout::Layout;
use crate::vale::tune::{Outcome, Trigger};
use crate::{Config, Error, Growth, Mode, SublimeCms};

fn force(s: &mut SublimeCms, counters: usize, stub_bits: usize) {
    let layout = Layout::new(counters, stub_bits).unwrap();
    s.active = s.active.repacked(layout).unwrap();
}

/// Layouts are changed at random moments, frozen levels keep whatever layout
/// they had, and both reference models must still agree on every counter.
#[test]
fn churn_with_forced_layouts_and_retuning() {
    let shapes = [
        (1, 63),
        (7, 63),
        (3, 1),
        (96, 1),
        (96, 3),
        (17, 2),
        (64, 5),
        (13, 11),
    ];
    for seed in (0..8).step_by(stride(7)) {
        let growth = [Growth::Linear { first: 20 }, Growth::Sqrt { first: 40 }][seed as usize % 2];
        let mut t = Trio::new(turnstile(16, 3, growth));
        let mut rng = Rng::new(seed);
        for step in (0..4000).step_by(stride(10)) {
            let up = if step / 800 % 2 == 0 { 8 } else { 2 };
            let key = rng.below(30) * rng.below(2);
            if rng.below(10) < up {
                t.insert(key);
            } else {
                t.remove(key);
            }
            if rng.below(40) == 0 {
                let before = logical(&t.sketch);
                if rng.below(2) == 0 {
                    t.sketch.retune().unwrap();
                } else {
                    let (c, s) = shapes[rng.below(8) as usize];
                    force(&mut t.sketch, c, s);
                }
                assert_eq!(logical(&t.sketch), before);
                t.check();
            }
        }
        t.check();
    }
}

#[test]
#[cfg_attr(miri, ignore = "needs 12,000 updates of a wide table")]
fn a_new_level_triggers_tuning() {
    let mut s = SublimeCms::new(turnstile(1024, 3, Growth::Linear { first: 2000 })).unwrap();
    for key in 0..12_000 {
        s.insert(key).unwrap();
    }
    s.validate().unwrap();
    let (trigger, _) = s.tuner.last.unwrap();
    assert_eq!(trigger, Trigger::Expansion);
    assert!(s.stats().retunes + s.stats().retune_skips >= 1);
}

/// Expansion, contraction and tuning all rebuild the table. An update that did
/// two of them would take twice as long as necessary.
#[test]
#[cfg_attr(miri, ignore = "needs 420,000 updates")]
fn an_update_rebuilds_at_most_once() {
    let mut adjacent = 0;
    for growth in [
        Growth::Sqrt { first: 1000 },
        Growth::Sqrt { first: 4096 },
        Growth::Linear { first: 1024 },
    ] {
        let mut s = SublimeCms::new(turnstile(256, 3, growth)).unwrap();
        let (mut before, mut resized_last) = (s.stats(), false);
        let up = (0..70_000).map(|key| (true, key));
        let down = (1..70_000).rev().map(|key| (false, key));
        for (add, key) in up.chain(down) {
            if add {
                s.insert(key).unwrap();
            } else {
                s.remove_known(key).unwrap();
            }
            let now = s.stats();
            let resized = now.width != before.width;
            let tuned = (now.retunes, now.retune_skips) != (before.retunes, before.retune_skips);
            assert!(!(resized && tuned), "{growth:?}: {now:?}");
            adjacent += u32::from(resized_last && tuned);
            (before, resized_last) = (now, resized);
        }
        s.validate().unwrap();
    }
    // The case at stake: tuning was already due when the width changed.
    assert!(adjacent >= 5, "{adjacent}");
}

/// A stream that keeps crossing a threshold must not put tuning off forever.
#[test]
#[cfg_attr(miri, ignore = "needs 20,000 updates and 40 rebuilds")]
fn frequent_level_changes_do_not_postpone_tuning() {
    let mut s = SublimeCms::new(turnstile(1024, 3, Growth::Linear { first: 1000 })).unwrap();
    for _ in 0..20 {
        // Expands at 1001 items and contracts at 499.
        for key in s.total()..1001 {
            s.insert(key).unwrap();
        }
        for key in (499..1001).rev() {
            s.remove_known(key).unwrap();
        }
    }
    let stats = s.stats();
    assert_eq!((stats.expansions, stats.contractions), (20, 20));
    // 20,000 updates, and at most 6144 between attempts.
    assert!(stats.retunes + stats.retune_skips >= 3, "{stats:?}");
    s.validate().unwrap();
}

/// After a contraction the counters are expected to shrink further, so the
/// layout is chosen for what they are now.
#[test]
#[cfg_attr(miri, ignore = "needs 200,000 updates")]
fn contraction_leaves_no_room_for_growth() {
    let mut s = SublimeCms::new(turnstile(1024, 3, Growth::Sqrt { first: 100_000 })).unwrap();
    for key in 0..100_001 {
        s.insert(key).unwrap();
    }
    assert_eq!(s.width(), 2048);
    let mut left = (0..100_001).rev();
    while s.width() == 2048 {
        s.remove_known(left.next().unwrap()).unwrap();
    }
    let attempts = s.stats().retunes + s.stats().retune_skips;
    // Tails everywhere make the attempt urgent. That is no sign of growth.
    force(&mut s, 96, 3);
    while s.stats().retunes + s.stats().retune_skips == attempts {
        s.remove_known(left.next().unwrap()).unwrap();
    }
    assert_eq!(
        s.tuner.last,
        Some((Trigger::Contraction, Outcome::Repacked))
    );
    let automatic = s.stats().active_bytes;
    s.retune().unwrap();
    assert_eq!(s.stats().active_bytes, automatic);
    s.validate().unwrap();
}

#[test]
#[cfg_attr(miri, ignore = "needs 400,000 updates")]
fn tails_trigger_tuning_and_disappear() {
    // A fixed table under steady load outgrows five-bit stubs.
    let mut s = SublimeCms::new(turnstile(256, 2, Growth::Fixed)).unwrap();
    let mut rng = Rng::new(1);
    let mut most_tails = 0;
    for _ in 0..400_000 {
        s.insert(rng.next()).unwrap();
        most_tails = most_tails.max(s.stats().tail_chunks);
    }
    assert!(most_tails > 0);
    assert!(s.stats().retunes >= 2);
    assert_eq!(s.tuner.last.unwrap().0, Trigger::TailPressure);
    // Mean 1562: plain u64 counters would take 4096 bytes.
    assert!(s.stats().active_bytes < 1500, "{:?}", s.stats());
    s.validate().unwrap();
}

/// Counters that grow at the same pace outgrow their chunks together. Tuning
/// must not wait until all of them have tails.
#[test]
#[cfg_attr(miri, ignore = "needs 1.2 million updates")]
fn synchronized_growth_stays_small() {
    for (depth, growth) in [
        (5, Growth::Fixed),
        (3, Growth::Fixed),
        (5, Growth::Sqrt { first: 16_384 }),
        (3, Growth::Linear { first: 1024 }),
    ] {
        let mut s = SublimeCms::new(turnstile(1024, depth, growth)).unwrap();
        let mut worst = 0.0_f64;
        for key in 0..300_000 {
            s.insert(key).unwrap();
            if key % 16 == 0 {
                let plain = s.width() * depth * 8;
                worst = worst.max(s.stats().active_bytes as f64 / plain as f64);
            }
        }
        assert!(
            worst < 0.4,
            "{growth:?}, depth {depth}: {worst} of plain u64"
        );
        s.validate().unwrap();
    }
}

#[test]
#[cfg_attr(miri, ignore = "needs 400,000 updates")]
fn deletions_trigger_tuning() {
    let mut s = SublimeCms::new(turnstile(256, 2, Growth::Fixed)).unwrap();
    for key in 0..200_000 {
        s.insert(key % 5000).unwrap();
    }
    s.retune().unwrap();
    let full = s.stats().active_bytes;
    let mut dropped = false;
    for key in 0..199_000 {
        s.remove_known(key % 5000).unwrap();
        dropped |= s.tuner.last.unwrap() == (Trigger::DemandDrop, Outcome::Repacked);
    }
    assert!(dropped);
    assert!(s.stats().active_bytes * 2 < full);
    s.validate().unwrap();
}

/// Tuning that never pays off must become rare, even though the reason for it
/// persists.
#[test]
#[cfg_attr(miri, ignore = "needs a million updates")]
fn fruitless_attempts_back_off() {
    let mut s = SublimeCms::new(turnstile(4096, 1, Growth::Fixed)).unwrap();
    // Tall counters clustered in one chunk of an otherwise quiet table: the
    // cheapest layout is dense and gives that chunk a tail.
    let cluster: Vec<u64> = (0..)
        .filter(|&key| slot(key, 7, 0, 4096) < 24)
        .take(24)
        .collect();
    let mut rng = Rng::new(4);
    let updates = 1 << 20;
    for i in 0..updates {
        s.insert(match i % 100 {
            0 => rng.next(),
            _ => cluster[rng.below(24) as usize],
        })
        .unwrap();
    }
    let stats = s.stats();
    assert!(stats.tail_chunks * 100 > stats.chunks, "{stats:?}");
    assert_eq!(s.tuner.last.unwrap().0, Trigger::TailPressure);
    let attempts = stats.retunes + stats.retune_skips;
    // A fixed cooldown would allow 256.
    assert!((8..100).contains(&attempts), "{attempts}");
}

/// Asking for tuning when there is nothing to gain must not make the sketch
/// slower to react by itself.
#[test]
#[cfg_attr(miri, ignore = "needs 72,000 updates")]
fn requested_attempts_do_not_delay_automatic_ones() {
    let mut s = SublimeCms::new(turnstile(1024, 1, Growth::Fixed)).unwrap();
    for i in 0..40_000 {
        s.insert(i % 1000).unwrap();
    }
    s.retune().unwrap();
    let full = s.stats().active_bytes;
    for _ in 0..6 {
        s.retune().unwrap();
        assert_eq!(
            s.tuner.last,
            Some((Trigger::Manual, Outcome::NoBetterLayout))
        );
    }
    // A quarter is left after 30,000 deletions. Six fruitless automatic
    // attempts would postpone the next one by 32 * 1024 updates.
    for i in 0..32_000 {
        s.remove_known(i % 1000).unwrap();
    }
    assert_eq!(s.tuner.last, Some((Trigger::DemandDrop, Outcome::Repacked)));
    assert!(s.stats().active_bytes < full);
}

#[test]
#[cfg_attr(miri, ignore = "needs 100,000 updates")]
fn failed_tuning_is_reported_only_when_requested() {
    let mut s = SublimeCms::new(turnstile(256, 2, Growth::Fixed)).unwrap();
    for i in 0..100_000 {
        s.insert(i % 3000).unwrap();
        if i == 60_000 {
            force(&mut s, 1, 63);
        }
    }
    force(&mut s, 1, 63);
    s.validate().unwrap();
    let before = logical(&s);
    let mut failures = 0;
    for allowed in 0.. {
        let mut trial = s.clone();
        match fault::after(allowed, || trial.retune()) {
            Ok(()) => {
                assert_eq!(trial.tuner.last.unwrap().1, Outcome::Repacked);
                assert_eq!(logical(&trial), before);
                break;
            }
            Err(error) => {
                assert_eq!(error, Error::Allocation);
                assert_eq!(logical(&trial), before);
                assert_eq!(trial.stats().active_bytes, s.stats().active_bytes);
                assert_eq!(trial.stats().retune_skips, s.stats().retune_skips + 1);
                trial.validate().unwrap();
                failures += 1;
            }
        }
    }
    assert!(failures >= 1);

    // The same failure during automatic tuning does not fail the update.
    // This layout needs tails everywhere, so tuning is due after the cooldown.
    force(&mut s, 96, 3);
    let mut skipped = false;
    for i in 0..200_000 {
        let skips = s.stats().retune_skips;
        let total = s.total();
        match fault::after(0, || s.insert(i % 3000)) {
            Ok(()) => assert_eq!(s.total(), total + 1),
            // A carry that needs a new tail may fail; nothing changes then.
            Err(error) => assert_eq!((error, s.total()), (Error::Allocation, total)),
        }
        if s.stats().retune_skips > skips && s.tuner.last.unwrap().1 == Outcome::Failed {
            skipped = true;
            break;
        }
    }
    assert!(skipped);
    s.validate().unwrap();
}

#[test]
#[cfg_attr(miri, ignore = "needs 100,000 updates")]
fn estimates_do_not_depend_on_tuning() {
    let config = Config {
        mode: Mode::InsertOnly,
        ..turnstile(64, 4, Growth::Sqrt { first: 1000 })
    };
    let mut plain = SublimeCms::new(config).unwrap();
    let mut tuned = SublimeCms::new(config).unwrap();
    let mut rng = Rng::new(12);
    for i in 0..50_000 {
        let key = rng.below(500) * rng.below(500) / 300;
        plain.insert(key).unwrap();
        tuned.insert(key).unwrap();
        if i % 777 == 0 {
            tuned.retune().unwrap();
        }
    }
    for key in 0..2000 {
        assert_eq!(plain.estimate(key), tuned.estimate(key));
    }
    assert!(tuned.stats().active_bytes <= plain.stats().active_bytes);
}
