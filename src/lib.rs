//! Approximate frequencies of `u64` keys in a stream, in a table that widens
//! as the stream grows and packs its counters.
//!
//! [`SublimeCms`] is a Count-Min Sketch. An estimate is never below the true
//! number of occurrences and may be above it, because keys share counters.
//! Two things differ from the textbook structure:
//!
//! * The table can start small. When the number of items passes a threshold
//!   set by [`Growth`], every row doubles, so later items collide less.
//!   Collisions from before an expansion stay. In [`Mode::Turnstile`] the
//!   table also contracts after deletions, and is exact about it: the result
//!   is what the narrow table would have held.
//! * Counters have no fixed size. Each keeps a few low bits in place and
//!   borrows space for the rest from its 64-byte chunk, so a table of mostly
//!   small counts takes 5 to 8 bits per counter and any counter can still
//!   reach `u64::MAX`.
//!
//! ```
//! use sublime::{Config, Growth, Mode, SublimeCms};
//!
//! let mut sketch = SublimeCms::new(Config {
//!     width: 1024,
//!     growth: Growth::Sqrt { first: 4096 },
//!     mode: Mode::Turnstile,
//!     ..Config::default()
//! })?;
//! for key in [3, 3, 3, 8] {
//!     sketch.insert(key)?;
//! }
//! assert!(sketch.estimate(3) >= 3);
//!
//! // The caller must know that the key is still present.
//! sketch.remove_known(3)?;
//! assert!(sketch.estimate(3) >= 2);
//! assert_eq!(sketch.total(), 3);
//! # Ok::<(), sublime::Error>(())
//! ```
//!
//! # Choosing a configuration
//!
//! | | Width follows | Use when |
//! |---|---|---|
//! | [`Growth::Fixed`] | nothing | the stream length or the memory budget is known |
//! | [`Growth::Sqrt`] | √N | the length is unknown and the error may grow slowly |
//! | [`Growth::Linear`] | N | the error must stay nearly flat and memory may follow the stream |
//!
//! If the length is known, a fixed table of the final width is more accurate
//! than one that grew to it. More rows make a bad estimate less likely; each
//! row costs one memory access per operation. Turnstile mode keeps all
//! narrower tables, which about doubles the memory.
//!
//! # Cost
//!
//! With `d` rows of `w` counters, an update or a query touches `d` chunks of
//! 64 bytes. Some updates take longer, for one of these reasons at a time:
//!
//! * An expansion or contraction rebuilds the table, in time O(d·w). Both the
//!   old and the new table exist meanwhile.
//! * Automatic tuning looks for a better chunk layout, in time O(d·w). Attempts
//!   are usually max(1024, d·w) updates apart, or more. An eighth of that is
//!   enough when many counters outgrow their chunks at once.
//! * [`SublimeCms::clear`] resets the table, in time O(d·w). Dropping the last
//!   item only does so if the table was rebuilt since it was last empty.
//!
//! Memory has no fixed limit, even with [`Growth::Fixed`]. A chunk whose
//! counters outgrow it moves their high parts to a separate array of `u64`.
//! When many counters grow at the same pace this can happen to many chunks at
//! once, until the next tuning. [`SublimeCms::stats`] reports what is held.
//!
//! # Limits
//!
//! * Keys are mapped by a fixed, seeded mixing function. It is not meant to
//!   resist keys chosen by an adversary.
//! * Updates need `&mut`. The type is `Send` and `Sync`.
//! * There is no merging, no serialization and no list of frequent keys.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod address;
mod config;
mod error;
mod memory;
mod schedule;
mod sketch;
mod stats;
#[cfg(test)]
mod testing;
mod vale;
mod validate;

pub use config::{Config, Growth, Mode};
pub use error::Error;
pub use sketch::SublimeCms;
pub use stats::Stats;

/// Compiles and runs the examples of the package's front page.
#[cfg(doctest)]
#[doc = include_str!("../CRATE.md")]
struct FrontPage;
