/// A snapshot of the shape and cost of a sketch.
///
/// Sizes count allocated capacity, not just the part in use. Allocator
/// headers and the memory needed temporarily while a level is rebuilt are not
/// included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Insertions minus deletions.
    pub total: u64,
    /// Counters per row of the active level.
    pub width: usize,
    /// Number of rows.
    pub depth: usize,
    /// Number of levels held: the active one and all frozen ones.
    pub levels: usize,
    /// Low bits each active counter keeps in place.
    pub stub_bits: usize,
    /// Counters sharing one 64-byte chunk of the active level.
    pub counters_per_chunk: usize,
    /// Chunks of the active level.
    pub chunks: usize,
    /// Chunks of the active level whose extensions live in a separate tail.
    pub tail_chunks: usize,
    /// Heap bytes of the active level, tails and their table included.
    pub active_bytes: usize,
    /// Heap bytes of the frozen levels. Zero in insert-only mode.
    pub history_bytes: usize,
    /// Heap bytes of the working memory for updates.
    pub scratch_bytes: usize,
    /// All of the above plus the sketch value itself.
    pub retained_bytes: usize,
    /// Expansions since creation, [`clear`](crate::SublimeCms::clear) or the
    /// deletion of the last item.
    pub expansions: u64,
    /// Contractions since the same moment.
    pub contractions: u64,
    /// Layout changes since the same moment.
    pub retunes: u64,
    /// Tuning attempts that kept the layout since the same moment.
    pub retune_skips: u64,
}

/// Saturating event counters behind [`Stats`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Events {
    pub(crate) expansions: u64,
    pub(crate) contractions: u64,
    pub(crate) retunes: u64,
    pub(crate) retune_skips: u64,
}

/// Counts an event without ever wrapping.
pub(crate) fn note(counter: &mut u64) {
    *counter = counter.saturating_add(1);
}
