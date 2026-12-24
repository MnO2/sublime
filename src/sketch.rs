use std::fmt;
use std::mem::size_of;

use crate::address::{slot, Slots};
use crate::stats::{note, Events, Stats};
use crate::vale::layout::Layout;
use crate::vale::tune::{self, Outcome, Trigger, Tuner};
use crate::vale::{Level, Scratch};
use crate::{memory, schedule, Config, Error, Growth, Mode};

/// A Count-Min Sketch whose rows widen as the stream grows.
///
/// Estimates never fall below the true frequency as long as every deletion
/// names a key that is still present. The [crate documentation](crate)
/// describes configurations and costs.
///
/// Every call that returns an error leaves estimates, totals and width as
/// they were.
#[cfg_attr(test, derive(Clone))]
pub struct SublimeCms {
    pub(crate) config: Config,
    /// Insertions minus deletions.
    pub(crate) total: u64,
    /// Insertions since the sketch was last empty. Bounds every counter.
    pub(crate) inserted: u64,
    pub(crate) active: Level,
    /// Levels frozen by past expansions, narrowest first.
    pub(crate) history: Vec<Level>,
    /// Number of expansions separating the active width from the initial one.
    pub(crate) level: usize,
    /// Cached thresholds of `level`.
    pub(crate) grow_above: u128,
    pub(crate) contract_below: u128,
    pub(crate) events: Events,
    pub(crate) tuner: Tuner,
    scratch: Scratch,
}

impl SublimeCms {
    /// Creates an empty sketch.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] if a parameter is outside the range given in
    /// [`Config`], [`Error::CapacityOverflow`] or [`Error::Allocation`] if the
    /// table is too large. A system that overcommits memory may grant more
    /// than it has, which no error can report.
    pub fn new(config: Config) -> Result<Self, Error> {
        config.check()?;
        let active = Level::new(config.width, config.depth, Layout::DEFAULT)?;
        Ok(Self {
            tuner: Tuner::new(&active),
            active,
            scratch: Scratch::new(config.depth)?,
            config,
            total: 0,
            inserted: 0,
            history: Vec::new(),
            level: 0,
            grow_above: schedule::capacity(config.growth, 0),
            contract_below: 0,
            events: Events::default(),
        })
    }

    /// Adds one occurrence of `key`. The change is visible on return.
    ///
    /// Touches one chunk per row, or rebuilds the table if this item causes an
    /// expansion or if tuning is due.
    ///
    /// # Errors
    ///
    /// [`Error::CountOverflow`] after `u64::MAX` insertions without the sketch
    /// having been empty. [`Error::CapacityOverflow`] or
    /// [`Error::Allocation`] if an expansion or a long counter needs memory
    /// that is not available; the same call can be repeated later.
    pub fn insert(&mut self, key: u64) -> Result<(), Error> {
        let total = self.total.checked_add(1).ok_or(Error::CountOverflow)?;
        let inserted = self.inserted.checked_add(1).ok_or(Error::CountOverflow)?;
        if u128::from(total) > self.grow_above {
            self.expand(key)?;
        } else {
            let slots = self.slots(key);
            self.active.increment(&slots, &mut self.scratch)?;
        }
        self.total = total;
        self.inserted = inserted;
        self.after_update(false);
        Ok(())
    }

    /// Removes one occurrence of `key`, which the caller knows to be present.
    ///
    /// The sketch cannot check this. Removing an absent key may fail, but it
    /// may also succeed by lowering counters of other keys, whose estimates
    /// can then be too small until the sketch is cleared. With a growing table
    /// it can also block later deletions of keys that are present. Never delete
    /// a key because its estimate is positive.
    ///
    /// Removing the last item returns the sketch to its initial state,
    /// statistics included.
    ///
    /// # Errors
    ///
    /// [`Error::DeleteDisabled`] in [`Mode::InsertOnly`].
    /// [`Error::Underflow`] if the sketch is empty or the key cannot be
    /// present. [`Error::WrongDeletion`] if the table has to contract and
    /// cannot, because an earlier deletion named an absent key. That is not
    /// always noticed. [`Error::Allocation`] if a contraction or the reset needs
    /// memory that is not available.
    ///
    /// ```
    /// use sublime::{Config, Error, Mode, SublimeCms};
    ///
    /// let mode = Mode::Turnstile;
    /// let mut sketch = SublimeCms::new(Config { mode, ..Config::default() })?;
    /// sketch.insert(5)?;
    /// sketch.remove_known(5)?;
    /// assert_eq!(sketch.estimate(5), 0);
    /// assert_eq!(sketch.remove_known(5), Err(Error::Underflow));
    /// # Ok::<(), Error>(())
    /// ```
    pub fn remove_known(&mut self, key: u64) -> Result<(), Error> {
        if self.config.mode == Mode::InsertOnly {
            return Err(Error::DeleteDisabled);
        }
        let total = self.total.checked_sub(1).ok_or(Error::Underflow)?;
        let slots = self.slots(key);
        if total == 0 {
            return self.remove_last(&slots);
        }
        if u128::from(total) < self.contract_below {
            self.contract(&slots)?;
        } else {
            self.active.decrement(&slots, &mut self.scratch)?;
        }
        self.total = total;
        self.after_update(true);
        Ok(())
    }

    /// Removes the only item left and returns to the initial state.
    fn remove_last(&mut self, slots: &Slots) -> Result<(), Error> {
        if self.has_initial_shape() {
            // At the initial width every row adds up to the number of items,
            // even after wrong deletions. This leaves only zeros, so there is
            // no need to go over the table each time the sketch runs empty.
            self.active.decrement(slots, &mut self.scratch)?;
            self.active.forget_tails();
            self.forget_stream();
            return Ok(());
        }
        // A rebuild since the sketch was last empty has cost as much as this
        // one. Unlike a decrement, it would not notice a missing key.
        if !self.active.all_positive(slots) {
            return Err(Error::Underflow);
        }
        self.clear()
    }

    /// Upper bound on the number of retained occurrences of `key`.
    ///
    /// Zero means that the key is absent. A positive value does not mean that
    /// it is present, and can exceed [`total`](Self::total).
    pub fn estimate(&self, key: u64) -> u64 {
        // One row at a time. Collecting all addresses first, as updates have
        // to, doubles the time of a query with a single row.
        let (seed, width) = (self.config.seed, self.active.width());
        let mut least = u64::MAX;
        for row in 0..self.config.depth {
            let at = slot(key, seed, row, width);
            least = least.min(self.active.get(row, at).unwrap_or(u64::MAX));
        }
        least
    }

    /// Number of insertions minus deletions.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Current number of counters per row.
    pub fn width(&self) -> usize {
        self.active.width()
    }

    /// The configuration given at construction.
    pub fn config(&self) -> Config {
        self.config
    }

    /// Returns to the state of a newly created sketch.
    ///
    /// # Errors
    ///
    /// [`Error::Allocation`] if the initial table cannot be allocated. The
    /// contents are then still there.
    pub fn clear(&mut self) -> Result<(), Error> {
        if self.has_initial_shape() {
            self.active.clear();
        } else {
            self.active = Level::new(self.config.width, self.config.depth, Layout::DEFAULT)?;
            self.set_level(0);
        }
        self.forget_stream();
        Ok(())
    }

    /// Whether the active level has the width and layout of a new sketch.
    fn has_initial_shape(&self) -> bool {
        self.level == 0 && self.active.layout() == Layout::DEFAULT
    }

    /// Resets everything but the active level, which has to be empty.
    fn forget_stream(&mut self) {
        self.history = Vec::new();
        self.total = 0;
        self.inserted = 0;
        self.events = Events::default();
        self.tuner = Tuner::new(&self.active);
    }

    /// Repacks the active level into the smallest layout found, if that saves
    /// memory. Estimates do not change.
    ///
    /// Smaller layouts hold up to 96 counters per chunk instead of 64 and make
    /// updates and queries slower.
    ///
    /// Tuning also happens automatically after a change of width, when many
    /// counters have outgrown their chunk, and when deletions have freed much
    /// space. With [`Growth::Fixed`], small counts and no deletions none of
    /// these occur, and calling this once after a representative part of the
    /// stream saves up to a third.
    ///
    /// Takes several passes over the table.
    ///
    /// # Errors
    ///
    /// [`Error::Allocation`] if there is no room for a second table.
    ///
    /// ```
    /// # use sublime::{Config, Growth, SublimeCms};
    /// let growth = Growth::Fixed;
    /// let mut sketch = SublimeCms::new(Config { width: 4096, growth, ..Config::default() })?;
    /// (0..1000).try_for_each(|key| sketch.insert(key))?;
    /// let before = (sketch.estimate(1), sketch.stats().active_bytes);
    /// sketch.retune()?;
    /// assert_eq!(sketch.estimate(1), before.0);
    /// assert!(sketch.stats().active_bytes < before.1);
    /// # Ok::<(), sublime::Error>(())
    /// ```
    pub fn retune(&mut self) -> Result<(), Error> {
        self.tune(Trigger::Manual)
    }

    /// Automatic tuning is best effort: the update has already succeeded, so
    /// a failure is recorded but not reported.
    #[inline]
    fn after_update(&mut self, deletion: bool) {
        if self.tuner.tick(deletion) {
            if let Some(trigger) = self.tuner.trigger(&self.active, self.total) {
                let _ = self.tune(trigger);
            }
        }
    }

    #[cold]
    fn tune(&mut self, trigger: Trigger) -> Result<(), Error> {
        let mut result = Ok(());
        let outcome = match tune::repack(&self.active, trigger) {
            Ok(Ok(level)) => {
                self.active = level;
                Outcome::Repacked
            }
            Ok(Err(reason)) => reason,
            Err(error) => {
                result = Err(error);
                Outcome::Failed
            }
        };
        note(if outcome == Outcome::Repacked {
            &mut self.events.retunes
        } else {
            &mut self.events.retune_skips
        });
        self.tuner
            .finish(&self.active, self.total, trigger, outcome);
        result
    }

    /// Describes the current shape and memory use.
    ///
    /// Takes time proportional to the number of levels and tails.
    pub fn stats(&self) -> Stats {
        let layout = self.active.layout();
        let frozen: usize = self.history.iter().map(Level::heap_bytes).sum();
        let active_bytes = self.active.heap_bytes();
        let history_bytes = frozen + self.history.capacity() * size_of::<Level>();
        let scratch_bytes = self.scratch.heap_bytes();
        Stats {
            total: self.total,
            width: self.active.width(),
            depth: self.config.depth,
            levels: self.history.len() + 1,
            stub_bits: layout.stub_bits(),
            counters_per_chunk: layout.counters(),
            chunks: self.active.chunks(),
            tail_chunks: self.active.tail_chunks(),
            active_bytes,
            history_bytes,
            scratch_bytes,
            retained_bytes: size_of::<Self>() + active_bytes + history_bytes + scratch_bytes,
            expansions: self.events.expansions,
            contractions: self.events.contractions,
            retunes: self.events.retunes,
            retune_skips: self.events.retune_skips,
        }
    }

    pub(crate) fn slots(&self, key: u64) -> Slots {
        Slots::of(
            key,
            self.config.seed,
            self.active.width(),
            self.config.depth,
        )
    }

    /// Doubles the width and applies the insertion that required it.
    fn expand(&mut self, key: u64) -> Result<(), Error> {
        let mut next = self.active.doubled()?;
        let slots = Slots::of(key, self.config.seed, next.width(), self.config.depth);
        next.increment(&slots, &mut self.scratch)?;
        if self.config.mode == Mode::Turnstile {
            memory::reserve_exact(&mut self.history, 1)?;
        }
        let previous = std::mem::replace(&mut self.active, next);
        if self.config.mode == Mode::Turnstile {
            self.history.push(previous);
        }
        self.set_level(self.level + 1);
        note(&mut self.events.expansions);
        self.tuner.note_level(&self.active, Trigger::Expansion);
        Ok(())
    }

    /// Halves the width while applying the deletion that allowed it.
    fn contract(&mut self, slots: &Slots) -> Result<(), Error> {
        let parent = self.history.last().ok_or(Error::Invariant)?;
        self.active = self.active.folded(parent, slots)?;
        self.history.pop();
        self.set_level(self.level - 1);
        note(&mut self.events.contractions);
        self.tuner.note_level(&self.active, Trigger::Contraction);
        Ok(())
    }

    fn set_level(&mut self, level: usize) {
        let growth: Growth = self.config.growth;
        self.level = level;
        self.grow_above = schedule::capacity(growth, level);
        self.contract_below = schedule::contract_below(growth, level);
    }
}

impl fmt::Debug for SublimeCms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SublimeCms")
            .field("config", &self.config)
            .field("stats", &self.stats())
            .field("last_tuning", &self.tuner.last)
            .finish_non_exhaustive()
    }
}
