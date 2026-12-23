use crate::vale::{unshare, Reader};
use crate::{memory, schedule, Error, Mode, SublimeCms};

fn ensure(condition: bool) -> Result<(), Error> {
    if condition {
        Ok(())
    } else {
        Err(Error::Invariant)
    }
}

impl SublimeCms {
    /// Checks every structural invariant by scanning the whole sketch.
    ///
    /// The checks are the same in release builds. They cover the encoding of
    /// every chunk, the thresholds, and that the counters of every row add up
    /// to exactly the retained items, plus the copies that expansions made.
    /// They notice a single wrong counter, but not two errors in a row that
    /// cancel out. They cannot tell whether a deletion named an absent key,
    /// though they may fail after one.
    ///
    /// Time is linear in the number of counters of all levels. One row of
    /// working memory is allocated.
    ///
    /// # Errors
    ///
    /// [`Error::Invariant`] if a check fails, [`Error::Allocation`] if the
    /// working memory is not available.
    pub fn validate(&self) -> Result<(), Error> {
        self.config.check()?;
        self.check_geometry()?;
        for level in self.history.iter().chain([&self.active]) {
            level.check()?;
        }
        for row in 0..self.config.depth {
            self.check_row(row)?;
        }
        Ok(())
    }

    fn check_geometry(&self) -> Result<(), Error> {
        let Self {
            config,
            total,
            level,
            ..
        } = *self;
        let shift = u32::try_from(level).map_err(|_| Error::Invariant)?;
        let width = config
            .width
            .checked_mul(1_usize.checked_shl(shift).ok_or(Error::Invariant)?);
        ensure(width == Some(self.active.width()) && self.active.depth() == config.depth)?;

        let grow_above = schedule::capacity(config.growth, level);
        let contract_below = schedule::contract_below(config.growth, level);
        ensure(self.grow_above == grow_above && self.contract_below == contract_below)?;
        ensure(u128::from(total) <= grow_above && u128::from(total) >= contract_below)?;
        ensure(total <= self.inserted)?;
        ensure(total > 0 || (level == 0 && self.inserted == 0))?;

        match config.mode {
            Mode::InsertOnly => {
                ensure(self.history.is_empty() && self.inserted == total)?;
                if level > 0 {
                    ensure(u128::from(total) > schedule::capacity(config.growth, level - 1))?;
                }
            }
            Mode::Turnstile => {
                ensure(self.history.len() == level)?;
                for (j, frozen) in self.history.iter().enumerate() {
                    ensure(frozen.width() == config.width << j && frozen.depth() == config.depth)?;
                }
            }
        }
        Ok(())
    }

    /// Projects one row through every frozen level and checks its sums.
    fn check_row(&self, row: usize) -> Result<(), Error> {
        let mut cells = memory::with_capacity(self.active.width())?;
        let mut active = Reader::new(&self.active);
        for slot in 0..self.active.width() {
            cells.push(active.get(row, slot)?);
        }
        self.check_cells(&cells)?;
        for parent in self.history.iter().rev() {
            let mut shared = Reader::new(parent);
            for slot in 0..parent.width() {
                let other = cells[slot + parent.width()];
                cells[slot] = unshare(cells[slot], other, shared.get(row, slot)?)
                    .map_err(|_| Error::Invariant)?;
            }
            cells.truncate(parent.width());
            self.check_cells(&cells)?;
        }
        // Wider levels need no check of their own: an error there, or in a
        // frozen level, changes this sum as well.
        let sum: u128 = cells.iter().map(|&cell| u128::from(cell)).sum();
        ensure(sum == self.row_sum())
    }

    fn check_cells(&self, cells: &[u64]) -> Result<(), Error> {
        ensure(cells.iter().all(|&cell| cell <= self.inserted))
    }

    /// Sum of the counters of a row after all frozen levels have been
    /// projected out. Relies on a level that fits the number of items.
    fn row_sum(&self) -> u128 {
        let total = u128::from(self.total);
        if self.config.mode == Mode::Turnstile {
            return total;
        }
        // Without frozen levels the copies remain. Each expansion doubled the
        // sum when the items had just reached the capacity.
        let (mut sum, mut seen) = (0, 0);
        for level in 0..self.level {
            let top = schedule::capacity(self.config.growth, level);
            sum = 2 * (sum + top - seen);
            seen = top;
        }
        sum + total - seen
    }
}
