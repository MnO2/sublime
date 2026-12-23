//! Choice of the chunk layout for the counters at hand.

use super::arena::SLOT_BYTES;
use super::layout::{Chunk, Layout, MAX_COUNTERS};
use super::{trits, Level, Reader};
use crate::Error;
use std::mem::size_of;

/// Layouts measured exactly after the pessimistic estimate has ranked all.
const FINALISTS: usize = 8;
/// Denser layouts that are measured as well because the estimate, a bound
/// that holds for any distribution, tends to reject them needlessly.
const DENSE: usize = 6;
const SHORTLIST: usize = FINALISTS + DENSE;
/// The shortlist plus the current and the default layout.
const MEASURED: usize = SHORTLIST + 2;

/// Why tuning was considered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trigger {
    /// The width doubled.
    Expansion,
    /// The width halved.
    Contraction,
    /// More than one chunk in a hundred has a tail.
    TailPressure,
    /// Deletions made the counters much shorter.
    DemandDrop,
    /// The caller asked for it.
    Manual,
}

/// How an attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The level was repacked.
    Repacked,
    /// No layout promised enough savings.
    NoBetterLayout,
    /// The rebuilt level turned out not to be small enough.
    NoMeasuredSaving,
    /// The rebuild failed, for example for lack of memory.
    Failed,
}

/// Exact cost of storing the counters of a level in one layout.
#[derive(Debug, Clone, Copy)]
struct Measure {
    layout: Layout,
    /// Chunk being filled and the fragments it needs so far.
    chunk: usize,
    fragments: usize,
    tails: usize,
}

impl Measure {
    fn new(layout: Layout) -> Self {
        Self {
            layout,
            chunk: 0,
            fragments: 0,
            tails: 0,
        }
    }

    #[inline]
    fn add(&mut self, row: usize, slot: usize, width: usize, value: u64) {
        let need = trits::fragments(value >> self.layout.stub_bits());
        if need > 0 {
            let counters = self.layout.counters();
            let chunk = row * width.div_ceil(counters) + slot / counters;
            if chunk != self.chunk {
                self.close();
                self.chunk = chunk;
            }
            self.fragments += need;
        }
    }

    fn close(&mut self) {
        self.tails += usize::from(self.fragments > self.layout.fragments());
        self.fragments = 0;
    }

    fn bytes(&self, width: usize, depth: usize) -> u64 {
        let counters = self.layout.counters();
        chunk_bytes(width, depth, counters) + self.tails as u64 * tail_bytes(counters)
    }
}

/// Bytes of all chunks. Candidates can be 64 times as large as the level at
/// hand, which a 32-bit `usize` may not be able to express.
fn chunk_bytes(width: usize, depth: usize, counters: usize) -> u64 {
    depth as u64 * width.div_ceil(counters) as u64 * size_of::<Chunk>() as u64
}

/// Heap bytes per tail: the high parts, the slot and its free-list entry.
fn tail_bytes(counters: usize) -> u64 {
    (counters * size_of::<u64>() + SLOT_BYTES) as u64
}

/// Whether `new` bytes are enough of an improvement over `old`. Automatic
/// tuning asks for at least five percent.
fn worthwhile(old: u64, new: u64, automatic: bool) -> bool {
    if automatic {
        u128::from(new) * 100 <= u128::from(old) * 95
    } else {
        new < old
    }
}

/// Repacks `level` into the cheapest layout found, if that saves memory.
/// Values never change. Uses two passes over the counters plus the rebuild.
///
/// While counters grow, automatic tuning looks for the layout that will be
/// cheapest after every counter has grown by the average of the next cooldown.
/// A layout that just fits today would soon overflow in all chunks at once.
pub(crate) fn repack(level: &Level, trigger: Trigger) -> Result<Result<Level, Outcome>, Error> {
    let before = level.heap_bytes() as u64;
    let automatic = trigger != Trigger::Manual;
    let growth = match trigger {
        Trigger::Expansion | Trigger::TailPressure => {
            Tuner::cooldown(level).div_ceil(level.width() as u64)
        }
        Trigger::Contraction | Trigger::DemandDrop | Trigger::Manual => 0,
    };
    let accept = |bytes| worthwhile(before, bytes, automatic);
    let Some(layout) = choose(level, growth, accept)? else {
        return Ok(Err(Outcome::NoBetterLayout));
    };
    let next = level.repacked(layout)?;
    if worthwhile(before, next.heap_bytes() as u64, automatic) {
        Ok(Ok(next))
    } else {
        Ok(Err(Outcome::NoMeasuredSaving))
    }
}

/// The cheapest measured layout whose size is accepted, for counters that are
/// larger than now by `growth`.
fn choose(
    level: &Level,
    growth: u64,
    accept: impl Fn(u64) -> bool,
) -> Result<Option<Layout>, Error> {
    let (width, depth) = (level.width(), level.depth());
    let mut lengths = [0_u64; 65];
    visit(level, |_, _, value| {
        let value = value.saturating_add(growth);
        lengths[(64 - value.leading_zeros()) as usize] += 1;
    })?;

    let current = level.layout();
    let mut measures = [Measure::new(current); MEASURED];
    let mut used = 1;
    let shortlist = shortlist(&lengths, width, depth);
    for layout in shortlist.into_iter().flatten().chain([Layout::DEFAULT]) {
        if measures[..used].iter().all(|m| m.layout != layout) {
            measures[used] = Measure::new(layout);
            used += 1;
        }
    }
    let measures = &mut measures[..used];
    let shortest = measures.iter().map(|m| m.layout.stub_bits()).min();
    let shortest = shortest.unwrap_or(0);
    visit(level, |row, slot, value| {
        let value = value.saturating_add(growth);
        // Most counters fit their stub in every candidate.
        if value >> shortest != 0 {
            for measure in measures.iter_mut() {
                measure.add(row, slot, width, value);
            }
        }
    })?;
    measures.iter_mut().for_each(Measure::close);

    // Ties keep the current layout, then prefer fewer tails, shorter stubs
    // and more counters per chunk.
    let best = measures.iter().min_by_key(|m| {
        (
            m.bytes(width, depth),
            m.layout != current,
            m.tails,
            m.layout.stub_bits(),
            MAX_COUNTERS - m.layout.counters(),
        )
    });
    Ok(best
        .filter(|m| accept(m.bytes(width, depth)))
        .map(|m| m.layout))
}

fn visit(level: &Level, mut each: impl FnMut(usize, usize, u64)) -> Result<(), Error> {
    let mut source = Reader::new(level);
    for row in 0..level.depth() {
        for slot in 0..level.width() {
            each(row, slot, source.get(row, slot)?);
        }
    }
    Ok(())
}

/// Ranks every layout by estimated size, given how many counters have each
/// bit length.
///
/// The share of chunks that overflow is bounded with the one-sided variance
/// estimate `c * var / (room - c * mean)^2`, as if counters were independent.
/// They are not, so this only decides which layouts get measured. The second
/// part of the list assumes no tails for layouts with room for three standard
/// deviations.
fn shortlist(lengths: &[u64; 65], width: usize, depth: usize) -> [Option<Layout>; SHORTLIST] {
    let cells = lengths.iter().sum::<u64>() as f64;
    let mut cautious = Ranking::<FINALISTS>::new();
    let mut dense = Ranking::<DENSE>::new();
    for stub_bits in 1..=63 {
        let (mut mean, mut square) = (0.0, 0.0);
        for (length, &count) in lengths.iter().enumerate().skip(stub_bits + 1) {
            // Assume the largest number of this length.
            let high = u64::MAX >> (64 - (length - stub_bits));
            let need = trits::fragments(high) as f64;
            mean += count as f64 / cells * need;
            square += count as f64 / cells * need * need;
        }
        let variance = (square - mean * mean).max(0.0);
        let mut densest = None;
        for counters in 1..=Layout::max_counters(stub_bits) {
            let Ok(layout) = Layout::new(counters, stub_bits) else {
                continue;
            };
            let c = counters as f64;
            let slack = layout.fragments() as f64 - c * mean;
            let overfull = if slack > 0.0 {
                (c * variance / (slack * slack)).min(1.0)
            } else {
                1.0
            };
            let bare = chunk_bytes(width, depth, counters) as f64;
            let tail = tail_bytes(counters) as f64;
            let cost = bare * (1.0 + overfull * tail / size_of::<Chunk>() as f64);
            cautious.insert(cost, layout);
            if slack >= 3.0 * (c * variance).sqrt() {
                densest = Some((bare, layout));
            }
        }
        if let Some((cost, layout)) = densest {
            dense.insert(cost, layout);
        }
    }
    let mut both = cautious.layouts().chain(dense.layouts());
    std::array::from_fn(|_| both.next().flatten())
}

/// The `N` cheapest layouts seen, in ascending order of cost.
struct Ranking<const N: usize>([Option<(f64, Layout)>; N]);

impl<const N: usize> Ranking<N> {
    fn new() -> Self {
        Self([None; N])
    }

    /// Earlier entries win ties.
    fn insert(&mut self, cost: f64, layout: Layout) {
        let cheaper = |entry: &Option<(f64, Layout)>| match entry {
            Some((other, _)) => cost < *other,
            None => true,
        };
        if let Some(rank) = self.0.iter().position(cheaper) {
            self.0[rank..].rotate_right(1);
            self.0[rank] = Some((cost, layout));
        }
    }

    fn layouts(self) -> impl Iterator<Item = Option<Layout>> {
        self.0.into_iter().map(|e| e.map(|(_, layout)| layout))
    }
}

/// Decides when automatic tuning runs.
///
/// Attempts are usually at least one cooldown, `max(1024, counters)` updates,
/// apart. From the second fruitless one in a row on, each doubles the distance
/// until the width changes or an attempt succeeds. Fruitless attempts that the
/// caller asked for do not count.
///
/// Tails that spread quickly cannot wait that long, because each takes eight
/// times the space of its chunk. An attempt can follow after an eighth of the
/// cooldown if more than [`URGENT_PERCENT`] of the chunks have tails and the
/// number of tails has doubled since the last attempt. The distance keeps the
/// amortized cost constant, and the doubling limits how many attempts in a row
/// can be fruitless.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tuner {
    /// Updates since the previous attempt.
    age: u64,
    /// Age at which the triggers are examined next.
    look: u64,
    /// Age from which any trigger is enough.
    due: u64,
    /// Fruitless automatic attempts in a row, capped.
    patience: u32,
    /// The latest change of width since the previous attempt.
    resized: Option<Trigger>,
    deleted: bool,
    /// State of the level at the previous attempt.
    fragments: u64,
    tails: usize,
    total: u64,
    pub(crate) last: Option<(Trigger, Outcome)>,
}

const MIN_COOLDOWN: u64 = 1024;
const MAX_PATIENCE: u32 = 6;
/// Fraction of the cooldown after which urgent attempts are allowed.
const URGENT_SHARE: u64 = 8;
/// Tails that make an attempt urgent, in percent of the chunks. They add about
/// a quarter to the size of the level.
const URGENT_PERCENT: u128 = 3;

impl Tuner {
    pub(crate) fn new(level: &Level) -> Self {
        Self {
            age: 0,
            look: Self::urgent_cooldown(level),
            due: Self::cooldown(level),
            patience: 0,
            resized: None,
            deleted: false,
            fragments: 0,
            tails: 0,
            total: 0,
            last: None,
        }
    }

    fn cooldown(level: &Level) -> u64 {
        MIN_COOLDOWN.max(level.cells())
    }

    fn urgent_cooldown(level: &Level) -> u64 {
        MIN_COOLDOWN.max(level.cells() / URGENT_SHARE)
    }

    /// Records that the current update has replaced the active level.
    ///
    /// That update is still to be counted, so an attempt can follow from the
    /// next one on. Two rebuilds in one update would double the longest pause.
    /// A longer distance could put attempts off forever if the width changes
    /// again and again.
    pub(crate) fn note_level(&mut self, level: &Level, change: Trigger) {
        self.resized = Some(change);
        self.patience = 0;
        self.due = self.due.min(self.age.saturating_add(Self::cooldown(level)));
        self.look = self.look.min(self.due).max(self.age.saturating_add(2));
        self.tails = 0;
    }

    /// Counts one update and tells whether to examine the triggers.
    #[inline]
    pub(crate) fn tick(&mut self, deletion: bool) -> bool {
        self.deleted |= deletion;
        self.age = self.age.saturating_add(1);
        self.age >= self.look
    }

    /// The reason to tune now, if any. Otherwise looks again a little later.
    pub(crate) fn trigger(&mut self, level: &Level, total: u64) -> Option<Trigger> {
        let shorter = self.fragments.saturating_sub(level.fragments());
        let urgent = self.urgent(level);
        let trigger = if !urgent && self.age < self.due {
            None
        } else if self.resized.is_some() {
            // Comes first because tails may be left over from the change. They
            // say nothing about whether the counters are growing.
            self.resized
        } else if urgent || level.tail_chunks() > level.chunks() / 100 {
            Some(Trigger::TailPressure)
        } else if self.deleted && (shorter > level.cells() || total <= self.total / 4) {
            // Two bits per counter less: either one fragment on average, or
            // a quarter of the previous mean.
            Some(Trigger::DemandDrop)
        } else {
            None
        };
        if trigger.is_none() {
            self.look = self.age.saturating_add(MIN_COOLDOWN);
        }
        trigger
    }

    fn urgent(&self, level: &Level) -> bool {
        let tails = level.tail_chunks();
        self.age >= Self::urgent_cooldown(level)
            && tails as u128 * 100 > level.chunks() as u128 * URGENT_PERCENT
            && tails / 2 >= self.tails
    }

    /// Records an attempt on what is now the active level.
    pub(crate) fn finish(&mut self, level: &Level, total: u64, trigger: Trigger, outcome: Outcome) {
        self.patience = match (outcome, trigger) {
            (Outcome::Repacked, _) => 0,
            (_, Trigger::Manual) => self.patience,
            _ => (self.patience + 1).min(MAX_PATIENCE),
        };
        self.age = 0;
        self.look = Self::urgent_cooldown(level);
        self.due = Self::cooldown(level) << self.patience.saturating_sub(1);
        self.resized = None;
        self.deleted = false;
        self.fragments = level.fragments();
        self.tails = level.tail_chunks();
        self.total = total;
        self.last = Some((trigger, outcome));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::oracle::Rng;
    use crate::vale::layout::every_layout;

    /// Exhaustive search with real rebuilds.
    fn cheapest(level: &Level) -> usize {
        every_layout()
            .map(|layout| level.repacked(layout).unwrap().heap_bytes())
            .min()
            .unwrap()
    }

    fn skewed(width: usize, depth: usize, scale: u64, seed: u64) -> Level {
        let mut rng = Rng::new(seed);
        Level::from_fn(width, depth, Layout::DEFAULT, |_, _| {
            scale * 1000 / (1 + rng.below(1000))
        })
    }

    #[test]
    fn measures_agree_with_real_rebuilds() {
        for (scale, seed) in [(1, 1), (30, 2), (5000, 3)] {
            let level = skewed(256, 2, scale, seed);
            for layout in every_layout().step_by(7) {
                let mut measure = Measure::new(layout);
                visit(&level, |row, slot, value| {
                    measure.add(row, slot, 256, value)
                })
                .unwrap();
                measure.close();
                let rebuilt = level.repacked(layout).unwrap();
                assert_eq!(measure.tails, rebuilt.tail_chunks());
                // Table growth is amortized, so real tables can be larger.
                let slack = rebuilt.heap_bytes() as u64 - measure.bytes(256, 2);
                let table = (measure.tails + 4) * SLOT_BYTES;
                assert!(slack <= table as u64, "{slack}");
            }
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "rebuilds a level in every layout, 21 times")]
    fn finds_layouts_close_to_the_optimum() {
        for scale in [0, 1, 4, 50, 1000, 1 << 20, 1 << 45] {
            for seed in 0..3 {
                let level = skewed(1024, 3, scale, seed);
                let best = cheapest(&level);
                let tuned = match repack(&level, Trigger::Manual).unwrap() {
                    Ok(tuned) => tuned,
                    Err(_) => level.clone(),
                };
                tuned.check().unwrap();
                assert!(tuned.heap_bytes() <= level.heap_bytes());
                assert!(
                    tuned.heap_bytes() * 100 <= best * 115,
                    "scale {scale}: {} vs {best}",
                    tuned.heap_bytes()
                );
            }
        }
    }

    #[test]
    fn small_savings_are_left_alone() {
        assert!(worthwhile(100, 95, true) && !worthwhile(100, 96, true));
        assert!(worthwhile(100, 99, false) && !worthwhile(100, 100, false));
        // Already optimal: a second attempt keeps the layout.
        let level = repack(&skewed(1024, 3, 50, 1), Trigger::Manual)
            .unwrap()
            .unwrap();
        for trigger in [Trigger::Contraction, Trigger::DemandDrop, Trigger::Manual] {
            assert!(matches!(
                repack(&level, trigger),
                Ok(Err(Outcome::NoBetterLayout))
            ));
        }
    }

    /// Equal counters are the hard case: once one chunk is full, all are.
    #[test]
    fn growing_counters_get_room_for_one_cooldown() {
        // The smallest level whose cooldown is one update per counter.
        let (width, depth) = (256, 4);
        let level = Level::from_fn(width, depth, Layout::new(40, 2).unwrap(), |_, _| 63);
        let after = |trigger| {
            let tuned = repack(&level, trigger).unwrap().unwrap();
            let layout = tuned.layout();
            let grown = Level::from_fn(width, depth, layout, |_, _| 63 + depth as u64);
            (tuned.tail_chunks(), grown.tail_chunks(), grown.chunks())
        };
        for trigger in [Trigger::Expansion, Trigger::TailPressure] {
            let (now, later, _) = after(trigger);
            assert_eq!((now, later), (0, 0));
        }
        for trigger in [Trigger::Contraction, Trigger::DemandDrop, Trigger::Manual] {
            let (now, later, chunks) = after(trigger);
            assert_eq!((now, later), (0, chunks));
        }
    }

    /// Steps of `MIN_COOLDOWN` updates until `trigger` answers.
    fn wait(tuner: &mut Tuner, level: &Level) -> u64 {
        (1..)
            .find(|_| {
                (0..MIN_COOLDOWN).any(|_| tuner.tick(false)) && tuner.trigger(level, 1).is_some()
            })
            .unwrap()
    }

    #[test]
    #[cfg_attr(miri, ignore = "needs levels with 32,768 counters")]
    fn only_spreading_tails_shorten_the_cooldown() {
        // 32 x 1024 counters in 512 chunks: 32 steps, or 4 when urgent.
        let make = |tails: usize| {
            Level::from_fn(32 * 1024, 1, Layout::DEFAULT, |_, slot| {
                u64::from(slot % 64 < 32 && slot / 64 < tails) << 40
            })
        };
        assert_eq!((make(15).chunks(), make(15).tail_chunks()), (512, 15));
        let calm = make(0);
        let fresh = |level| wait(&mut Tuner::new(&calm), level);
        // Three percent are 15.4 chunks.
        assert_eq!((fresh(&make(15)), fresh(&make(16))), (32, 4));

        // After an attempt that left 20 tails, 39 are no news but 40 are.
        let after = |tails, outcome| {
            let mut tuner = Tuner::new(&calm);
            tuner.finish(&make(20), 1, Trigger::TailPressure, outcome);
            wait(&mut tuner, &make(tails))
        };
        assert_eq!(after(39, Outcome::Repacked), 32);
        assert_eq!(after(40, Outcome::Repacked), 4);
        // Fruitless attempts back off, unless the tails keep spreading.
        assert_eq!(after(39, Outcome::NoBetterLayout), 32);
        let mut tuner = Tuner::new(&calm);
        for _ in 0..3 {
            tuner.finish(&make(20), 1, Trigger::TailPressure, Outcome::NoBetterLayout);
        }
        assert_eq!(wait(&mut tuner.clone(), &make(39)), 128);
        assert_eq!(wait(&mut tuner.clone(), &make(40)), 4);
        // A new level has other tails, so the old number means nothing.
        tuner.note_level(&calm, Trigger::Expansion);
        assert_eq!(wait(&mut tuner, &make(39)), 4);
    }

    #[test]
    fn requested_attempts_leave_the_back_off_alone() {
        let level = Level::new(1024, 2, Layout::DEFAULT).unwrap();
        let mut tuner = Tuner::new(&level);
        let mut due = |trigger, outcome| {
            tuner.finish(&level, 1, trigger, outcome);
            tuner.due / Tuner::cooldown(&level)
        };
        assert_eq!(due(Trigger::Manual, Outcome::NoBetterLayout), 1);
        for expected in [1, 2, 4] {
            assert_eq!(
                due(Trigger::TailPressure, Outcome::NoBetterLayout),
                expected
            );
            assert_eq!(due(Trigger::Manual, Outcome::NoBetterLayout), expected);
            assert_eq!(due(Trigger::Manual, Outcome::Failed), expected);
        }
        assert_eq!(due(Trigger::Manual, Outcome::Repacked), 1);
        assert_eq!(due(Trigger::TailPressure, Outcome::Failed), 1);
    }

    /// 16 rows of 2^22 counters take 64 MiB, which 32-bit targets can hold. A
    /// chunk per counter would take 4 GiB, which `usize` cannot express there.
    #[test]
    fn large_tables_are_ranked_correctly_on_32_bit() {
        let (width, depth) = (1 << 22, 16);
        let cells = width as u64 * depth as u64;
        let mut lengths = [0; 65];
        lengths[3] = cells;
        let list = shortlist(&lengths, width, depth);
        assert_eq!(list[0], Some(Layout::new(96, 3).unwrap()));
        for layout in list.into_iter().flatten() {
            let bytes = Measure::new(layout).bytes(width, depth);
            assert_eq!(
                bytes / 64,
                16 * (1_u64 << 22).div_ceil(layout.counters() as u64)
            );
        }
        let single = Measure::new(Layout::new(1, 3).unwrap());
        assert_eq!(single.bytes(width, depth), 1 << 32);
    }

    #[test]
    fn rankings_keep_the_cheapest_in_order() {
        let mut rng = Rng::new(6);
        for _ in 0..50 {
            let mut ranking = Ranking::<4>::new();
            let mut all = Vec::new();
            for layout in every_layout().take(rng.below(12) as usize) {
                let cost = rng.below(6) as f64;
                ranking.insert(cost, layout);
                all.push((cost, layout));
            }
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            let expected: Vec<_> = all.iter().take(4).map(|&(_, l)| l).collect();
            assert_eq!(ranking.layouts().flatten().collect::<Vec<_>>(), expected);
        }
    }
}
