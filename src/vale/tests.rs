use super::layout::every_layout;
use super::*;
use crate::address;
use crate::memory::fault;
use crate::testing::oracle::Rng;
use crate::testing::stride;

impl Level {
    pub(crate) fn from_fn(
        width: usize,
        depth: usize,
        layout: Layout,
        mut value: impl FnMut(usize, usize) -> u64,
    ) -> Self {
        let mut builder = Builder::new(width, depth, layout).unwrap();
        for row in 0..depth {
            for slot in 0..width {
                builder.push(value(row, slot)).unwrap();
            }
        }
        builder.finish().unwrap()
    }

    fn values(&self) -> Vec<Vec<u64>> {
        let row = |r| (0..self.width).map(|s| self.get(r, s).unwrap()).collect();
        (0..self.depth).map(row).collect()
    }
}

/// Slots of an arbitrary key, for tests that only need valid addresses.
fn any_slots(rng: &mut Rng, keys: u64, width: usize, depth: usize) -> Slots {
    Slots::of(rng.below(keys), 1, width, depth)
}

fn small_layouts() -> impl Iterator<Item = Layout> {
    let shapes = [
        (1, 1),
        (1, 63),
        (2, 3),
        (3, 31),
        (7, 63),
        (5, 1),
        (16, 1),
        (16, 27),
        (17, 2),
        (64, 5),
        (64, 6),
        (96, 1),
        (96, 3),
        (90, 2),
        (31, 7),
    ];
    shapes.into_iter().map(|(c, s)| Layout::new(c, s).unwrap())
}

#[test]
fn random_steps_match_plain_counters() {
    let mut spilled = 0;
    for (i, layout) in small_layouts().enumerate().step_by(stride(5)) {
        // Few keys give tall counters, many keys fill whole pools.
        for (width, depth, keys) in [(16, 1, 6), (32, 3, 6), (128, 2, 300)] {
            let mut rng = Rng::new(i as u64 * 100 + width as u64);
            let mut level = Level::new(width, depth, layout).unwrap();
            let mut plain = vec![vec![0_u64; width]; depth];
            let mut scratch = Scratch::new(depth).unwrap();
            for step in (0..6000).step_by(stride(750)) {
                let slots = any_slots(&mut rng, keys, width, depth);
                let cells: Vec<_> = slots.as_slice().iter().copied().enumerate().collect();
                let up = rng.below(10) < if step / 1500 % 2 == 0 { 8 } else { 2 };
                if up {
                    level.increment(&slots, &mut scratch).unwrap();
                    cells.iter().for_each(|&(r, s)| plain[r][s] += 1);
                } else if cells.iter().all(|&(r, s)| plain[r][s] > 0) {
                    assert!(level.all_positive(&slots));
                    level.decrement(&slots, &mut scratch).unwrap();
                    cells.iter().for_each(|&(r, s)| plain[r][s] -= 1);
                } else {
                    assert!(!level.all_positive(&slots));
                    let result = level.decrement(&slots, &mut scratch);
                    assert_eq!(result, Err(Error::Underflow));
                }
                for &(r, s) in &cells {
                    assert_eq!(level.get(r, s), Ok(plain[r][s]));
                }
                if step % 50 == 0 {
                    level.check().unwrap();
                    assert_eq!(level.values(), plain);
                }
                spilled = spilled.max(level.tail_chunks());
            }
            level.check().unwrap();
            assert_eq!(level.values(), plain);
        }
    }
    assert!(cfg!(miri) || spilled > 1, "{spilled}");
}

/// Carries and borrows at every power of three, next to busy neighbours, in
/// every layout.
#[test]
fn carries_leave_neighbours_alone() {
    let mut rng = Rng::new(2);
    for layout in every_layout() {
        let (c, s) = (layout.counters(), layout.stub_bits());
        let width = 16.max(c.next_power_of_two());
        let slots = Slots::of(3, 1, width, 1);
        let target = slots.as_slice()[0];
        let mut scratch = Scratch::new(1).unwrap();
        let mut power = 1_u64;
        let mut round = 0;
        while u128::from(power) << s <= 1 << 63 {
            round += 1;
            let boundary = power << s;
            let level = Level::from_fn(width, 1, layout, |_, slot| {
                if slot == target {
                    boundary - 1
                } else {
                    rng.next() >> (64 - rng.below(s as u64 + 3).clamp(1, 63))
                }
            });
            let before = level.values();
            let mut level = level;
            for expected in [boundary, boundary + 1] {
                level.increment(&slots, &mut scratch).unwrap();
                assert_eq!(level.get(0, target), Ok(expected));
                level.check().unwrap();
            }
            for expected in [boundary, boundary - 1] {
                level.decrement(&slots, &mut scratch).unwrap();
                assert_eq!(level.get(0, target), Ok(expected));
                level.check().unwrap();
            }
            assert_eq!(level.values(), before);
            // Every power for small stubs, a sample for the rest.
            power = power.saturating_mul(if cfg!(miri) {
                3_u64.pow(13)
            } else if s < 8 || round % 2 == 0 {
                3
            } else {
                27
            });
        }
    }
}

#[test]
fn counters_reach_the_top_of_the_range_and_stop() {
    for layout in small_layouts().step_by(stride(5)) {
        for fill in [0, u64::MAX] {
            let slots = Slots::of(3, 1, 128, 2);
            let hit = |row: usize, slot: usize| slots.as_slice()[row] == slot;
            let mut level = Level::from_fn(128, 2, layout, |row, slot| {
                if hit(row, slot) {
                    u64::MAX - 2
                } else {
                    fill
                }
            });
            let mut scratch = Scratch::new(2).unwrap();
            level.increment(&slots, &mut scratch).unwrap();
            level.increment(&slots, &mut scratch).unwrap();
            assert_eq!(level.get(0, slots.as_slice()[0]), Ok(u64::MAX));
            let before = level.values();
            assert_eq!(
                level.increment(&slots, &mut scratch),
                Err(Error::CountOverflow)
            );
            assert_eq!(level.values(), before);
            level.check().unwrap();
        }
    }
}

/// Counters that all grow at once force tails; draining them releases every
/// tail again, and the freed slots are reused.
#[test]
#[cfg_attr(miri, ignore = "needs 150,000 updates")]
fn tails_are_created_released_and_reused() {
    let layout = Layout::new(96, 3).unwrap();
    let mut level = Level::new(128, 1, layout).unwrap();
    let mut scratch = Scratch::new(1).unwrap();
    let keys: Vec<u64> = (0..128)
        .map(|slot| {
            (0..)
                .find(|&k| address::slot(k, 1, 0, 128) == slot)
                .unwrap()
        })
        .collect();
    let mut previous = None;
    for _ in 0..3 {
        for _ in 0..200 {
            for &key in &keys {
                level
                    .increment(&Slots::of(key, 1, 128, 1), &mut scratch)
                    .unwrap();
            }
        }
        level.check().unwrap();
        assert_eq!(level.tail_chunks(), 2);
        assert_eq!(level.arena.slots(), 2);
        assert_eq!(
            *previous.get_or_insert(level.arena.heap_bytes()),
            level.arena.heap_bytes()
        );
        for _ in 0..200 {
            for &key in &keys {
                level
                    .decrement(&Slots::of(key, 1, 128, 1), &mut scratch)
                    .unwrap();
            }
        }
        level.check().unwrap();
        assert_eq!((level.tail_chunks(), level.fragments), (0, 0));
        assert_eq!(level.arena.slots(), 2);
        assert!(level.chunks.iter().all(|&chunk| chunk == Chunk::EMPTY));
    }
}

/// The hysteresis keeps a counter that oscillates at the boundary from
/// moving between pool and tail.
#[test]
fn oscillation_at_capacity_does_not_move_the_chunk() {
    let layout = Layout::new(16, 1).unwrap();
    let slots = Slots::of(3, 1, 16, 1);
    let target = slots.as_slice()[0];
    // Pool holds 239 fragments; all but the target use 15 each.
    assert_eq!(layout.fragments(), 239);
    let mut level = Level::from_fn(16, 1, layout, |_, slot| {
        if slot == target {
            2 * 3_u64.pow(12) + 1
        } else {
            2 * 3_u64.pow(13)
        }
    });
    assert_eq!(level.fragments, 239);
    let mut scratch = Scratch::new(1).unwrap();
    for _ in 0..20 {
        level.increment(&slots, &mut scratch).unwrap();
        level.decrement(&slots, &mut scratch).unwrap();
    }
    assert_eq!(level.tail_chunks(), 0);
    // Push the target over a digit boundary, then swing around it.
    let mut level = Level::from_fn(16, 1, layout, |_, slot| {
        if slot == target {
            2 * 3_u64.pow(13) - 1
        } else {
            2 * 3_u64.pow(13)
        }
    });
    level.increment(&slots, &mut scratch).unwrap();
    assert_eq!(level.tail_chunks(), 1);
    let held = level.arena.heap_bytes();
    fault::after(0, || {
        for _ in 0..20 {
            level.decrement(&slots, &mut scratch).unwrap();
            level.increment(&slots, &mut scratch).unwrap();
        }
    });
    assert_eq!((level.tail_chunks(), level.arena.heap_bytes()), (1, held));
    level.check().unwrap();
}

#[test]
fn rebuilding_preserves_counters() {
    let mut rng = Rng::new(9);
    for from in small_layouts().step_by(stride(7)) {
        for to in small_layouts().step_by(stride(5)) {
            let depth = 2;
            let parent = Level::from_fn(32, depth, from, |_, _| rng.next() >> (20 + rng.below(44)));
            let same = parent.repacked(to).unwrap();
            same.check().unwrap();
            assert_eq!(same.layout(), to);
            assert_eq!(same.values(), parent.values());

            let wide = parent.repacked(to).unwrap().doubled().unwrap();
            wide.check().unwrap();
            for (narrow, wide) in parent.values().iter().zip(wide.values()) {
                assert_eq!(wide[..32], narrow[..]);
                assert_eq!(wide[32..], narrow[..]);
            }

            // Fold after independent changes to both halves.
            let changed = Level::from_fn(64, depth, to, |row, slot| {
                wide.get(row, slot).unwrap() + rng.below(9) + 1
            });
            let removed = any_slots(&mut rng, 6, 64, depth);
            let folded = changed.folded(&parent, &removed).unwrap();
            folded.check().unwrap();
            for row in 0..depth {
                for slot in 0..32 {
                    let read = |s: usize| {
                        i128::from(changed.get(row, s).unwrap())
                            - i128::from(removed.as_slice()[row] == s)
                    };
                    let expected =
                        read(slot) + read(slot + 32) - i128::from(parent.get(row, slot).unwrap());
                    assert_eq!(i128::from(folded.get(row, slot).unwrap()), expected);
                }
            }
        }
    }
}

#[test]
fn unsharing_uses_wide_intermediates() {
    assert_eq!(unshare(9, 6, 7), Ok(8));
    assert_eq!(unshare(u64::MAX, u64::MAX, u64::MAX), Ok(u64::MAX));
    assert_eq!(unshare(u64::MAX, 5, 5), Ok(u64::MAX));
    assert_eq!(unshare(3, 0, 4), Err(Error::WrongDeletion));
    assert_eq!(unshare(u64::MAX, 1, 0), Err(Error::Invariant));
}

/// Several rows can spill in the same update. Failing any single request
/// must leave all of them untouched.
#[test]
fn simultaneous_spills_are_atomic() {
    let layout = Layout::new(16, 27).unwrap();
    let depth = 5;
    let slots = Slots::of(3, 1, 16, depth);
    let hit = |row: usize, slot: usize| slots.as_slice()[row] == slot;
    let make = || {
        Level::from_fn(16, depth, layout, |row, slot| {
            // 31 fragments: seven extensions of four and one of three.
            match (hit(row, slot), slot) {
                (true, _) => (9 << 27) - 1,
                (false, 0..=7)
                    if (0..8).filter(|&s| !hit(row, s)).position(|s| s == slot) < Some(7) =>
                {
                    9 << 27
                }
                _ => 5,
            }
        })
    };
    let mut scratch = Scratch::new(depth).unwrap();
    let mut done = make();
    assert_eq!((done.fragments, done.tail_chunks()), (31 * depth as u64, 0));
    done.increment(&slots, &mut scratch).unwrap();
    assert_eq!(done.tail_chunks(), depth);
    let mut failures = 0;
    for allowed in 0.. {
        let mut level = make();
        let before = level.values();
        if fault::after(allowed, || level.increment(&slots, &mut scratch)).is_ok() {
            break;
        }
        failures += 1;
        assert_eq!((level.values(), level.tail_chunks()), (before, 0));
        // Tails prepared for other rows would be memory nobody accounts for.
        assert!(scratch.changes.is_empty());
        level.check().unwrap();
        level.increment(&slots, &mut scratch).unwrap();
        assert_eq!(level.values(), done.values());
    }
    // One tail per row, the slot table and the free list.
    assert_eq!(failures, depth + 2);
}

#[test]
fn check_detects_corruption() {
    let layout = Layout::new(24, 3).unwrap();
    let good = Level::from_fn(32, 2, layout, |row, slot| {
        if row == 0 {
            (slot as u64) << 30
        } else {
            slot as u64
        }
    });
    good.check().unwrap();
    assert!(good.tail_chunks() >= 1);
    type Damage = fn(&mut Level);
    let broken: [(&str, Damage); 9] = [
        ("total", |l| l.fragments += 1),
        ("mode", |l| l.chunks[2].0[7] ^= 1 << 63),
        ("padding", |l| {
            let at = l.layout.stub_at(10);
            bits::put(&mut l.chunks[3].0, at, 3, 1)
        }),
        ("bitmap", |l| {
            let at = l.layout.overflow_at(0);
            bits::assign(&mut l.chunks[0].0, at, true)
        }),
        ("shared tail", |l| {
            let chunk = l.chunks[0];
            l.chunks[2] = chunk
        }),
        ("dangling tail", |l| {
            let chunk = &mut l.chunks[0];
            l.layout.set_tail(chunk, 99)
        }),
        ("leaked tail", |l| l.chunks[0] = Chunk::EMPTY),
        ("missing chunk", |l| {
            l.chunks.pop();
        }),
        ("free list", |l| l.arena.corrupt_free_list(0)),
    ];
    for (name, damage) in broken {
        let mut level = good.clone();
        damage(&mut level);
        assert_eq!(level.check(), Err(Error::Invariant), "{name}");
        // Reading damaged storage must not panic.
        for row in 0..2 {
            for slot in 0..24 {
                let _ = level.get(row, slot);
            }
        }
    }
}
