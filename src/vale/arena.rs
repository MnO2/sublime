//! Storage for the high parts of chunks whose extension pool is too small.

use crate::{memory, Error};
use std::mem::size_of;

type Tail = Option<Vec<u64>>;

/// Bookkeeping bytes per tail.
pub(crate) const SLOT_BYTES: usize = size_of::<Tail>() + size_of::<u32>();

/// Tails addressed by index. Released slots own no heap memory and are reused
/// before the table grows.
#[derive(Debug, Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Arena {
    slots: Vec<Tail>,
    free: Vec<u32>,
}

impl Arena {
    /// Number of tails in use.
    pub(crate) fn live(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    #[inline]
    pub(crate) fn get(&self, index: u32) -> Option<&[u64]> {
        self.slots.get(index as usize)?.as_deref()
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, index: u32) -> Option<&mut [u64]> {
        self.slots.get_mut(index as usize)?.as_deref_mut()
    }

    /// Ensures that the next `count` insertions and any number of removals
    /// need no allocation.
    pub(crate) fn reserve(&mut self, count: usize) -> Result<(), Error> {
        let fresh = count.saturating_sub(self.free.len());
        let slots = self
            .slots
            .len()
            .checked_add(fresh)
            .filter(|&n| u32::try_from(n).is_ok())
            .ok_or(Error::CapacityOverflow)?;
        memory::reserve(&mut self.slots, fresh)?;
        let missing = slots - self.free.len();
        memory::reserve(&mut self.free, missing)
    }

    /// Stores a tail in previously reserved space.
    pub(crate) fn insert(&mut self, tail: Vec<u64>) -> u32 {
        if let Some(index) = self.free.pop() {
            self.slots[index as usize] = Some(tail);
            index
        } else {
            debug_assert!(self.slots.len() < self.slots.capacity());
            self.slots.push(Some(tail));
            (self.slots.len() - 1) as u32
        }
    }

    /// Frees a tail and its memory.
    pub(crate) fn remove(&mut self, index: u32) {
        if let Some(slot) = self.slots.get_mut(index as usize) {
            if slot.take().is_some() {
                debug_assert!(self.free.len() < self.free.capacity());
                self.free.push(index);
            }
        }
    }

    /// Heap memory held, unused capacity included.
    pub(crate) fn heap_bytes(&self) -> usize {
        let tails: usize = self.slots.iter().flatten().map(Vec::capacity).sum();
        self.slots.capacity() * size_of::<Tail>()
            + self.free.capacity() * size_of::<u32>()
            + tails * size_of::<u64>()
    }

    /// Checks the free list and that `used` marks exactly the live slots,
    /// each holding `counters` values.
    pub(crate) fn check(&self, used: &[bool], counters: usize) -> Result<(), Error> {
        let mut unclaimed = memory::filled(true, self.slots.len())?;
        for &index in &self.free {
            let claim = unclaimed.get_mut(index as usize).ok_or(Error::Invariant)?;
            if !std::mem::take(claim) {
                return Err(Error::Invariant);
            }
        }
        let consistent =
            used.len() == self.slots.len()
                && self.slots.iter().zip(used).zip(&unclaimed).all(
                    |((slot, &used), &unclaimed)| match slot {
                        Some(tail) => used && unclaimed && tail.len() == counters,
                        None => !used && !unclaimed,
                    },
                );
        if consistent {
            Ok(())
        } else {
            Err(Error::Invariant)
        }
    }

    /// Number of slots, live or free.
    pub(crate) fn slots(&self) -> usize {
        self.slots.len()
    }
}

#[cfg(test)]
impl Arena {
    pub(crate) fn corrupt_free_list(&mut self, index: u32) {
        self.free.push(index);
    }

    pub(crate) fn corrupt_slot(&mut self, index: u32) {
        self.slots[index as usize] = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fault;
    use crate::testing::oracle::Rng;
    use crate::testing::stride;
    use std::collections::BTreeMap;

    #[test]
    fn behaves_like_a_map_and_reuses_slots() {
        let mut arena = Arena::default();
        let mut model = BTreeMap::new();
        let mut rng = Rng::new(1);
        let mut peak = 0;
        for i in 0..5000 / stride(50) as u64 {
            if rng.below(5) < 3 - u64::from(model.len() > 40) * 2 {
                arena.reserve(1).unwrap();
                let index = arena.insert(vec![i; 3]);
                assert!(model.insert(index, i).is_none());
            } else if let Some(&index) = model.keys().nth(rng.below(40) as usize) {
                arena.remove(index);
                model.remove(&index);
                assert!(arena.get(index).is_none());
            }
            peak = peak.max(model.len());
            assert_eq!(arena.live(), model.len());
            let used: Vec<_> = (0..arena.slots())
                .map(|i| model.contains_key(&(i as u32)))
                .collect();
            arena.check(&used, 3).unwrap();
        }
        for (&index, &value) in &model {
            assert_eq!(arena.get(index), Some(&[value; 3][..]));
        }
        assert_eq!(arena.slots(), peak);
        let held = arena.heap_bytes();
        for index in model.into_keys() {
            arena.remove(index);
        }
        assert!(arena.heap_bytes() < held);
        assert_eq!(arena.live(), 0);
    }

    #[test]
    fn reservation_makes_later_steps_infallible() {
        let mut arena = Arena::default();
        assert_eq!(fault::after(0, || arena.reserve(5)), Err(Error::Allocation));
        assert_eq!(fault::after(1, || arena.reserve(5)), Err(Error::Allocation));
        arena.reserve(5).unwrap();
        let tails: Vec<_> = (0..5).map(|i| vec![i]).collect();
        fault::after(0, || {
            for tail in tails {
                arena.insert(tail);
            }
            for index in 0..5 {
                arena.remove(index);
            }
            arena.reserve(5).unwrap();
        });
    }

    #[test]
    fn check_detects_inconsistencies() {
        let mut arena = Arena::default();
        arena.reserve(3).unwrap();
        for i in 0..3 {
            arena.insert(vec![i; 2]);
        }
        arena.remove(1);
        let used = [true, false, true];
        arena.check(&used, 2).unwrap();
        assert!(arena.check(&used, 3).is_err());
        assert!(arena.check(&[true; 3], 2).is_err());
        assert!(arena.check(&used[..2], 2).is_err());
        for bad in [1, 0, 3] {
            let mut copy = arena.clone();
            copy.corrupt_free_list(bad);
            assert!(copy.check(&used, 2).is_err());
        }
        let mut copy = arena.clone();
        copy.corrupt_slot(0);
        assert!(copy.check(&used, 2).is_err());
    }
}
