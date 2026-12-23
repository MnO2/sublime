//! Fallible allocation. Every heap request of the crate goes through here so
//! that tests can fail each one in turn.

use crate::Error;
use std::alloc::Layout;

fn check_size<T>(len: usize) -> Result<(), Error> {
    Layout::array::<T>(len)
        .map(|_| ())
        .map_err(|_| Error::CapacityOverflow)
}

/// Makes room for `additional` more elements without over-allocating.
pub(crate) fn reserve_exact<T>(vec: &mut Vec<T>, additional: usize) -> Result<(), Error> {
    let len = vec
        .len()
        .checked_add(additional)
        .ok_or(Error::CapacityOverflow)?;
    if len <= vec.capacity() {
        return Ok(());
    }
    check_size::<T>(len)?;
    #[cfg(test)]
    fault::checkpoint()?;
    vec.try_reserve_exact(additional)
        .map_err(|_| Error::Allocation)
}

/// Makes room for `additional` more elements with amortized growth.
pub(crate) fn reserve<T>(vec: &mut Vec<T>, additional: usize) -> Result<(), Error> {
    let len = vec
        .len()
        .checked_add(additional)
        .ok_or(Error::CapacityOverflow)?;
    if len <= vec.capacity() {
        return Ok(());
    }
    check_size::<T>(len)?;
    #[cfg(test)]
    fault::checkpoint()?;
    vec.try_reserve(additional).map_err(|_| Error::Allocation)
}

/// An empty vector able to hold `capacity` elements.
pub(crate) fn with_capacity<T>(capacity: usize) -> Result<Vec<T>, Error> {
    let mut vec = Vec::new();
    reserve_exact(&mut vec, capacity)?;
    Ok(vec)
}

/// A vector of `len` copies of `value`.
pub(crate) fn filled<T: Clone>(value: T, len: usize) -> Result<Vec<T>, Error> {
    let mut vec = with_capacity(len)?;
    vec.resize(len, value);
    Ok(vec)
}

#[cfg(test)]
pub(crate) mod fault {
    use crate::Error;
    use std::cell::Cell;

    thread_local! {
        static REMAINING: Cell<Option<usize>> = const { Cell::new(None) };
    }

    pub(super) fn checkpoint() -> Result<(), Error> {
        REMAINING.with(|cell| match cell.get() {
            Some(0) => Err(Error::Allocation),
            Some(n) => {
                cell.set(Some(n - 1));
                Ok(())
            }
            None => Ok(()),
        })
    }

    /// Runs `body` with every request after the first `allowed` ones failing.
    pub(crate) fn after<R>(allowed: usize, body: impl FnOnce() -> R) -> R {
        REMAINING.with(|cell| cell.set(Some(allowed)));
        let result = body();
        REMAINING.with(|cell| cell.set(None));
        result
    }
}
