use std::fmt;

/// Everything that can go wrong. Each fallible call that returns an error
/// leaves the logical state of the sketch exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The requested [`Config`](crate::Config) is outside the supported range.
    InvalidConfig,
    /// A deletion was requested in [`Mode::InsertOnly`](crate::Mode::InsertOnly).
    DeleteDisabled,
    /// The key has no remaining occurrences, provided that every earlier
    /// deletion named a key that was present.
    Underflow,
    /// The table cannot contract, because an earlier deletion named an absent
    /// key. This says nothing about the key at hand.
    ///
    /// Insertions and queries go on, but deletions fail at this number of
    /// items, each after O(d·w) work. Only
    /// [`clear`](crate::SublimeCms::clear) is sure to help.
    WrongDeletion,
    /// The insertion budget of the current epoch (`u64::MAX`) is exhausted.
    CountOverflow,
    /// The required table does not fit in the address space.
    CapacityOverflow,
    /// The allocator refused a request.
    Allocation,
    /// The internal representation is inconsistent.
    Invariant,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidConfig => "invalid sketch configuration",
            Self::DeleteDisabled => "deletion is disabled in insert-only mode",
            Self::Underflow => "deletion of a key that cannot be present",
            Self::WrongDeletion => "an earlier deletion of an absent key prevents contraction",
            Self::CountOverflow => "insertion budget of this epoch is exhausted",
            Self::CapacityOverflow => "table size exceeds the address space",
            Self::Allocation => "memory allocation failed",
            Self::Invariant => "internal representation is inconsistent",
        })
    }
}

impl std::error::Error for Error {}
