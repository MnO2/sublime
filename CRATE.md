# sublime-sketch

A Count-Min Sketch for `u64` keys whose table widens with the stream and whose
counters are packed to 5–8 bits while counts are small. Written in safe Rust,
without dependencies.

```rust
use sublime::{Config, Growth, SublimeCms};

let mut sketch = SublimeCms::new(Config {
    width: 1024,                          // counters per row, a power of two
    depth: 3,                             // rows
    growth: Growth::Sqrt { first: 4096 }, // double the width at 4096, 16384, … items
    ..Config::default()                   // insertions only
})?;
for key in 0..10_000 {
    sketch.insert(key % 100)?;
}
assert!(sketch.estimate(42) >= 100);
assert_eq!(sketch.width(), 2048);
# Ok::<(), sublime::Error>(())
```

Estimates are never too small as long as deletions, if enabled with
`Mode::Turnstile`, only name keys that are present. The sketch cannot check
that.

## When it helps

It trades time for space. The space depends on how many items share a counter.
Medians over 5400 runs with synthetic streams:

| Items per counter, on average | up to 4 | 4–64 | 64–1024 | 1024–16384 |
|---|---|---|---|---|
| Bits per counter | 5.3 | 8 | 11 | 16 |

Times on one Apple M4 Pro, for a million items and three rows:

| | this crate | plain `u32` counters |
|---|---|---|
| update, fixed width | 20–30 ns | about 3 ns |
| update, growing table | 25–250 ns on average | |
| longest pause for a rebuild | 0.8–110 ms | none |
| query | 9–57 ns | 5–10 ns |

Use it when many sketches or a long tail of keys make memory the limit, or when
the length of the stream is unknown. Prefer plain counters when updates must be
as fast as possible, when nearly all items share a few keys, when memory has a
hard limit, or when a pause for rebuilding the table is not acceptable. If the
length is known, a fixed width is more accurate than a table that grew.

Memory has no guaranteed limit. It rises for a short time while a table is
rebuilt and when many counters outgrow their space together. For a million items
and three rows it stayed below a third of that of plain `u64` counters, rebuilds
included. The documentation of the crate explains this and the other limits.

## Status

Version 0.1.0 is not published and has no licence yet. It needs Rust 1.85 or
later. It has been run on arm64 macOS only; other targets were checked with an
interpreter, not on hardware.
