//! Variable-length counters packed into 64-byte chunks.

pub(crate) mod arena;
pub(crate) mod bits;
pub(crate) mod layout;
pub(crate) mod trits;
pub(crate) mod tune;

use crate::address::Slots;
use crate::{memory, Error};
use arena::Arena;
use layout::{Chunk, Layout, MAX_COUNTERS};

/// All counters of one width: `depth` rows, each split into chunks.
///
/// Counters of a row are assigned to chunks in order. The last chunk of a row
/// may have unused counters, which stay zero.
#[derive(Debug)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Level {
    width: usize,
    depth: usize,
    layout: Layout,
    chunks_per_row: usize,
    chunks: Vec<Chunk>,
    arena: Arena,
    /// Pool space all extensions would take, counting tails as if inline.
    fragments: u64,
}

/// The effect of a carry or borrow on one chunk, computed before anything is
/// modified.
#[derive(Debug)]
enum Change {
    /// Replace an inline chunk.
    Inline(Chunk),
    /// Replace an inline chunk by one with a new tail.
    Spill(Chunk, Vec<u64>),
    /// Store a new high part in the existing tail.
    Tail(u64),
    /// Replace a chunk with a tail by an inline one and release the tail.
    Return(Chunk),
}

/// Working memory for one update, bounded by the depth.
#[derive(Debug)]
pub(crate) struct Scratch {
    changes: Vec<Planned>,
}

/// A change and the difference it makes to the fragment total.
#[derive(Debug)]
struct Planned {
    change: Change,
    fragments: usize,
}

#[cfg(test)]
impl Clone for Scratch {
    fn clone(&self) -> Self {
        Self::new(self.changes.capacity()).unwrap()
    }
}

impl Scratch {
    pub(crate) fn new(depth: usize) -> Result<Self, Error> {
        Ok(Self {
            changes: memory::with_capacity(depth)?,
        })
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        self.changes.capacity() * std::mem::size_of::<Planned>()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Up,
    Down,
}

impl Level {
    /// All counters zero.
    pub(crate) fn new(width: usize, depth: usize, layout: Layout) -> Result<Self, Error> {
        let mut level = Self::unfilled(width, depth, layout)?;
        level
            .chunks
            .resize(level.chunks_per_row * depth, Chunk::EMPTY);
        Ok(level)
    }

    /// Reserves the chunks without creating them.
    fn unfilled(width: usize, depth: usize, layout: Layout) -> Result<Self, Error> {
        let chunks_per_row = width.div_ceil(layout.counters());
        let len = chunks_per_row
            .checked_mul(depth)
            .ok_or(Error::CapacityOverflow)?;
        Ok(Self {
            width,
            depth,
            layout,
            chunks_per_row,
            chunks: memory::with_capacity(len)?,
            arena: Arena::default(),
            fragments: 0,
        })
    }

    /// Zeroes every counter without allocating.
    pub(crate) fn clear(&mut self) {
        self.chunks.fill(Chunk::EMPTY);
        self.arena = Arena::default();
        self.fragments = 0;
    }

    /// Releases the table of tails once no counter needs one any more.
    pub(crate) fn forget_tails(&mut self) {
        debug_assert!(self.arena.live() == 0 && self.fragments == 0);
        self.arena = Arena::default();
    }

    pub(crate) fn width(&self) -> usize {
        self.width
    }

    pub(crate) fn depth(&self) -> usize {
        self.depth
    }

    pub(crate) fn layout(&self) -> Layout {
        self.layout
    }

    pub(crate) fn chunks(&self) -> usize {
        self.chunks.len()
    }

    pub(crate) fn tail_chunks(&self) -> usize {
        self.arena.live()
    }

    /// Number of counters. Cannot overflow: chunks for them exist.
    pub(crate) fn cells(&self) -> u64 {
        self.width as u64 * self.depth as u64
    }

    /// Pool space all extensions would take, counting tails as if inline.
    pub(crate) fn fragments(&self) -> u64 {
        self.fragments
    }

    /// Heap memory held, unused capacity included.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.chunks.capacity() * std::mem::size_of::<Chunk>() + self.arena.heap_bytes()
    }

    #[inline]
    fn locate(&self, row: usize, slot: usize) -> (usize, usize) {
        let counters = self.layout.counters();
        (row * self.chunks_per_row + slot / counters, slot % counters)
    }

    /// Value of one counter.
    #[inline]
    pub(crate) fn get(&self, row: usize, slot: usize) -> Result<u64, Error> {
        let (index, local) = self.locate(row, slot);
        let chunk = &self.chunks[index];
        let stub = self.layout.stub(&chunk.0, local);
        if self.layout.overflows(&chunk.0, local) {
            Ok(stub | self.high(chunk, local)? << self.layout.stub_bits())
        } else {
            Ok(stub)
        }
    }

    /// High part of a counter whose overflow bit is set.
    fn high(&self, chunk: &Chunk, local: usize) -> Result<u64, Error> {
        if chunk.has_tail() {
            let tail = self.arena.get(self.layout.tail_index(chunk));
            tail.and_then(|tail| tail.get(local).copied())
                .ok_or(Error::Invariant)
        } else {
            trits::read_high(&self.layout, chunk, local)
        }
    }

    /// Whether every addressed counter is positive.
    pub(crate) fn all_positive(&self, slots: &Slots) -> bool {
        slots.as_slice().iter().enumerate().all(|(row, &slot)| {
            let (index, local) = self.locate(row, slot);
            let words = &self.chunks[index].0;
            self.layout.stub(words, local) != 0 || self.layout.overflows(words, local)
        })
    }

    /// Adds one to every addressed counter, or changes no value on error.
    pub(crate) fn increment(&mut self, slots: &Slots, scratch: &mut Scratch) -> Result<(), Error> {
        self.step(slots, Step::Up, scratch)
    }

    /// Subtracts one from every addressed counter, or changes no value on
    /// error. Never allocates.
    pub(crate) fn decrement(&mut self, slots: &Slots, scratch: &mut Scratch) -> Result<(), Error> {
        self.step(slots, Step::Down, scratch)
    }

    #[inline]
    fn step(&mut self, slots: &Slots, step: Step, scratch: &mut Scratch) -> Result<(), Error> {
        // The stub value that cannot absorb the step.
        let edge = match step {
            Step::Up => self.layout.stub_max(),
            Step::Down => 0,
        };
        let mut carries = 0_u32;
        for (row, &slot) in slots.as_slice().iter().enumerate() {
            let (index, local) = self.locate(row, slot);
            let stub = self.layout.stub(&self.chunks[index].0, local);
            carries |= u32::from(stub == edge) << row;
        }
        if carries != 0 {
            if let Err(error) = self.prepare(slots, carries, step, scratch) {
                // Releases tails already built for other rows.
                scratch.changes.clear();
                return Err(error);
            }
        }
        for (row, &slot) in slots.as_slice().iter().enumerate() {
            if carries >> row & 1 == 0 {
                let (index, local) = self.locate(row, slot);
                let at = self.layout.stub_at(local);
                match step {
                    Step::Up => bits::increment(&mut self.chunks[index].0, at),
                    Step::Down => bits::decrement(&mut self.chunks[index].0, at),
                }
            }
        }
        if carries != 0 {
            self.commit(slots, carries, step, scratch);
        }
        Ok(())
    }

    /// Computes the change of every row in `carries` and secures the memory
    /// they need.
    #[cold]
    #[inline(never)]
    fn prepare(
        &mut self,
        slots: &Slots,
        carries: u32,
        step: Step,
        scratch: &mut Scratch,
    ) -> Result<(), Error> {
        debug_assert!(scratch.changes.is_empty());
        let mut spills = 0;
        for (row, &slot) in slots.as_slice().iter().enumerate() {
            if carries >> row & 1 == 1 {
                let (index, local) = self.locate(row, slot);
                let planned = self.plan(index, local, step)?;
                spills += usize::from(matches!(planned.change, Change::Spill(..)));
                scratch.changes.push(planned);
            }
        }
        if spills > 0 {
            self.arena.reserve(spills)?;
        }
        Ok(())
    }

    fn plan(&self, index: usize, local: usize, step: Step) -> Result<Planned, Error> {
        let chunk = &self.chunks[index];
        if chunk.has_tail() {
            return self.plan_tail(index, local, step);
        }
        let (change, fragments) = match step {
            Step::Up => match trits::carry(&self.layout, chunk, local)? {
                Some((chunk, added)) => (Change::Inline(chunk), added),
                None => return self.plan_spill(index, local),
            },
            Step::Down => {
                let (chunk, removed) = trits::borrow(&self.layout, chunk, local)?;
                (Change::Inline(chunk), removed)
            }
        };
        Ok(Planned { change, fragments })
    }

    /// Moves the high parts of a full chunk to a new tail and adds one.
    fn plan_spill(&self, index: usize, local: usize) -> Result<Planned, Error> {
        let mut values = [0; MAX_COUNTERS];
        self.load(index, &mut values)?;
        let values = &mut values[..self.layout.counters()];
        let before = trits::demand(&self.layout, values);
        values[local] += 1;
        let after = trits::demand(&self.layout, values);
        Ok(Planned {
            change: Change::Spill(trits::pack_low(&self.layout, values), self.tail_of(values)?),
            fragments: after - before,
        })
    }

    fn plan_tail(&self, index: usize, local: usize, step: Step) -> Result<Planned, Error> {
        let layout = &self.layout;
        let tail = self
            .arena
            .get(layout.tail_index(&self.chunks[index]))
            .ok_or(Error::Invariant)?;
        let old = *tail.get(local).ok_or(Error::Invariant)?;
        let high = match step {
            Step::Up if old == u64::MAX >> layout.stub_bits() => return Err(Error::CountOverflow),
            Step::Up => old + 1,
            Step::Down => old.checked_sub(1).ok_or(Error::Underflow)?,
        };
        let fragments = trits::fragments(high).abs_diff(trits::fragments(old));
        // Only a shorter extension can make the chunk fit again.
        if step == Step::Down && fragments > 0 {
            let demand: usize = tail.iter().map(|&high| trits::fragments(high)).sum();
            if self.returns_inline(demand - fragments) {
                let mut values = [0; MAX_COUNTERS];
                self.load(index, &mut values)?;
                values[local] -= 1;
                let chunk = trits::pack(layout, &values[..layout.counters()]);
                let change = Change::Return(chunk.ok_or(Error::Invariant)?);
                return Ok(Planned { change, fragments });
            }
        }
        Ok(Planned {
            change: Change::Tail(high),
            fragments,
        })
    }

    /// A chunk leaves its tail only once a quarter of the pool would be free,
    /// so that updates around the boundary do not allocate over and over.
    fn returns_inline(&self, demand: usize) -> bool {
        4 * demand <= 3 * self.layout.fragments()
    }

    fn tail_of(&self, values: &[u64]) -> Result<Vec<u64>, Error> {
        let mut tail = memory::with_capacity(values.len())?;
        tail.extend(values.iter().map(|v| v >> self.layout.stub_bits()));
        Ok(tail)
    }

    /// Applies prepared changes. Cannot fail.
    #[cold]
    #[inline(never)]
    fn commit(&mut self, slots: &Slots, carries: u32, step: Step, scratch: &mut Scratch) {
        let rows = (0..self.depth).filter(|row| carries >> row & 1 == 1);
        for (row, planned) in rows.zip(scratch.changes.drain(..)) {
            let (index, local) = self.locate(row, slots.as_slice()[row]);
            self.apply(index, local, step, planned.change);
            match step {
                Step::Up => self.fragments += planned.fragments as u64,
                Step::Down => self.fragments -= planned.fragments as u64,
            }
        }
    }

    fn apply(&mut self, index: usize, local: usize, step: Step, change: Change) {
        let layout = self.layout;
        match change {
            Change::Inline(chunk) => self.chunks[index] = chunk,
            Change::Spill(mut chunk, tail) => {
                layout.set_tail(&mut chunk, self.arena.insert(tail));
                self.chunks[index] = chunk;
            }
            Change::Tail(high) => {
                let chunk = &mut self.chunks[index];
                let stub = match step {
                    Step::Up => 0,
                    Step::Down => layout.stub_max(),
                };
                let id = layout.tail_index(chunk);
                bits::put(
                    &mut chunk.0,
                    layout.stub_at(local),
                    layout.stub_bits(),
                    stub,
                );
                bits::assign(&mut chunk.0, layout.overflow_at(local), high != 0);
                if let Some(tail) = self.arena.get_mut(id) {
                    tail[local] = high;
                }
            }
            Change::Return(chunk) => {
                self.arena.remove(layout.tail_index(&self.chunks[index]));
                self.chunks[index] = chunk;
            }
        }
    }

    /// Decodes a chunk, checking that its encoding is well formed.
    fn load(&self, index: usize, out: &mut [u64; MAX_COUNTERS]) -> Result<(), Error> {
        let layout = &self.layout;
        let chunk = &self.chunks[index];
        if !chunk.has_tail() {
            return trits::unpack(layout, chunk, out);
        }
        let tail = self
            .arena
            .get(layout.tail_index(chunk))
            .ok_or(Error::Invariant)?;
        if tail.len() != layout.counters() || !layout.is_padded(chunk) {
            return Err(Error::Invariant);
        }
        out.fill(0);
        for (local, &high) in tail.iter().enumerate() {
            let flagged = layout.overflows(&chunk.0, local);
            if flagged != (high != 0) || high > u64::MAX >> layout.stub_bits() {
                return Err(Error::Invariant);
            }
            out[local] = layout.stub(&chunk.0, local) | high << layout.stub_bits();
        }
        Ok(())
    }

    /// A level of twice the width in which both descendants of a counter
    /// start with its value.
    pub(crate) fn doubled(&self) -> Result<Self, Error> {
        let width = self.width.checked_mul(2).ok_or(Error::CapacityOverflow)?;
        let mut builder = Builder::new(width, self.depth, self.layout)?;
        let mut source = Reader::new(self);
        for row in 0..self.depth {
            for _ in 0..2 {
                for slot in 0..self.width {
                    builder.push(source.get(row, slot)?)?;
                }
            }
        }
        builder.finish()
    }

    /// Undoes [`doubled`](Self::doubled) while keeping the updates applied
    /// since. `parent` is the level frozen at that time and `removed` names
    /// counters of `self` to be read as one less than stored.
    ///
    /// Merging before subtracting tells the two reasons for a refusal apart:
    /// [`Error::WrongDeletion`] if the counters did not fit together to begin
    /// with, [`Error::Underflow`] if only this removal is one too many.
    pub(crate) fn folded(&self, parent: &Self, removed: &Slots) -> Result<Self, Error> {
        let width = parent.width;
        let mut builder = Builder::new(width, self.depth, parent.layout)?;
        let (mut left, mut right) = (Reader::new(self), Reader::new(self));
        let mut shared = Reader::new(parent);
        for (row, &gone) in removed.as_slice().iter().enumerate() {
            for slot in 0..width {
                let (a, b) = (left.get(row, slot)?, right.get(row, slot + width)?);
                let mut merged = unshare(a, b, shared.get(row, slot)?)?;
                if slot == gone % width {
                    let hit = if gone < width { a } else { b };
                    if hit == 0 || merged == 0 {
                        return Err(Error::Underflow);
                    }
                    merged -= 1;
                }
                builder.push(merged)?;
            }
        }
        builder.finish()
    }

    /// The same counters in another layout.
    pub(crate) fn repacked(&self, layout: Layout) -> Result<Self, Error> {
        let mut builder = Builder::new(self.width, self.depth, layout)?;
        let mut source = Reader::new(self);
        for row in 0..self.depth {
            for slot in 0..self.width {
                builder.push(source.get(row, slot)?)?;
            }
        }
        builder.finish()
    }

    /// Checks the encoding of every chunk and the bookkeeping.
    pub(crate) fn check(&self) -> Result<(), Error> {
        let ensure = |ok: bool| if ok { Ok(()) } else { Err(Error::Invariant) };
        let counters = self.layout.counters();
        ensure(self.layout == Layout::new(counters, self.layout.stub_bits())?)?;
        ensure(self.chunks_per_row == self.width.div_ceil(counters))?;
        ensure(Some(self.chunks.len()) == self.chunks_per_row.checked_mul(self.depth))?;

        let mut used = memory::filled(false, self.arena.slots())?;
        let mut values = [0; MAX_COUNTERS];
        let mut fragments = 0;
        for (index, chunk) in self.chunks.iter().enumerate() {
            self.load(index, &mut values)?;
            let first = index % self.chunks_per_row * counters;
            let present = counters.min(self.width - first);
            ensure(values[present..].iter().all(|&v| v == 0))?;
            fragments += trits::demand(&self.layout, &values[..present]) as u64;
            if chunk.has_tail() {
                let id = self.layout.tail_index(chunk) as usize;
                ensure(!std::mem::replace(&mut used[id], true))?;
            }
        }
        self.arena.check(&used, counters)?;
        ensure(fragments == self.fragments)
    }
}

/// Merges two descendants, removing the copy that expansion had added. Only
/// wrong deletions can have taken more than was there without it.
pub(crate) fn unshare(left: u64, right: u64, shared: u64) -> Result<u64, Error> {
    let value = (u128::from(left) + u128::from(right))
        .checked_sub(u128::from(shared))
        .ok_or(Error::WrongDeletion)?;
    u64::try_from(value).map_err(|_| Error::Invariant)
}

/// Sequential access that decodes each chunk once.
pub(crate) struct Reader<'a> {
    level: &'a Level,
    loaded: usize,
    values: [u64; MAX_COUNTERS],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(level: &'a Level) -> Self {
        Self {
            level,
            loaded: usize::MAX,
            values: [0; MAX_COUNTERS],
        }
    }

    #[inline]
    pub(crate) fn get(&mut self, row: usize, slot: usize) -> Result<u64, Error> {
        let (index, local) = self.level.locate(row, slot);
        if index != self.loaded {
            self.level.load(index, &mut self.values)?;
            self.loaded = index;
        }
        Ok(self.values[local])
    }
}

/// Packs counters given row by row in slot order.
struct Builder {
    level: Level,
    values: [u64; MAX_COUNTERS],
    pending: usize,
    left_in_row: usize,
}

impl Builder {
    fn new(width: usize, depth: usize, layout: Layout) -> Result<Self, Error> {
        Ok(Self {
            level: Level::unfilled(width, depth, layout)?,
            values: [0; MAX_COUNTERS],
            pending: 0,
            left_in_row: width,
        })
    }

    #[inline]
    fn push(&mut self, value: u64) -> Result<(), Error> {
        self.values[self.pending] = value;
        self.pending += 1;
        self.left_in_row -= 1;
        if self.pending == self.level.layout.counters() || self.left_in_row == 0 {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        let level = &mut self.level;
        let layout = level.layout;
        self.values[self.pending..].fill(0);
        let values = &self.values[..layout.counters()];
        let chunk = match trits::pack(&layout, values) {
            Some(chunk) => chunk,
            None => {
                let mut chunk = trits::pack_low(&layout, values);
                let tail = level.tail_of(values)?;
                level.arena.reserve(1)?;
                layout.set_tail(&mut chunk, level.arena.insert(tail));
                chunk
            }
        };
        level.fragments += trits::demand(&layout, values) as u64;
        level.chunks.push(chunk);
        self.pending = 0;
        if self.left_in_row == 0 {
            self.left_in_row = level.width;
        }
        Ok(())
    }

    fn finish(self) -> Result<Level, Error> {
        let expected = self.level.chunks_per_row * self.level.depth;
        if self.pending == 0 && self.level.chunks.len() == expected {
            Ok(self.level)
        } else {
            Err(Error::Invariant)
        }
    }
}

#[cfg(test)]
mod tests;
