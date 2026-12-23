//! Compares the reported sizes with what the allocator hands out.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use sublime::{Config, Growth, Mode, SublimeCms};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grow(size: usize) {
    let live = LIVE.fetch_add(size, Relaxed) + size;
    PEAK.fetch_max(live, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Old and new block can exist at the same time.
        grow(size);
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Everything runs in one test: the counters are global.
#[test]
fn reported_bytes_match_the_allocator() {
    for (growth, mode) in [
        (Growth::Sqrt { first: 256 }, Mode::Turnstile),
        (Growth::Linear { first: 100 }, Mode::Turnstile),
        (Growth::Linear { first: 100 }, Mode::InsertOnly),
        (Growth::Fixed, Mode::Turnstile),
    ] {
        let base = LIVE.load(Relaxed);
        let mut s = SublimeCms::new(Config {
            width: 64,
            depth: 3,
            seed: 7,
            growth,
            mode,
        })
        .unwrap();
        let empty = s.stats();
        let check = |s: &SublimeCms| {
            let stats = s.stats();
            let live = LIVE.load(Relaxed) - base;
            assert_eq!(
                stats.retained_bytes,
                live + std::mem::size_of::<SublimeCms>()
            );
            assert_eq!(
                stats.retained_bytes,
                std::mem::size_of::<SublimeCms>()
                    + stats.active_bytes
                    + stats.history_bytes
                    + stats.scratch_bytes
            );
        };
        check(&s);
        let key = |i: u64| match i % 3 {
            0 => i % 7,
            _ => i * 31 % 4000,
        };
        PEAK.store(LIVE.load(Relaxed), Relaxed);
        let mut largest = 0;
        for i in 0..60_000 {
            s.insert(key(i)).unwrap();
            if i % 61 == 0 {
                check(&s);
                largest = largest.max(s.stats().retained_bytes);
            }
        }
        check(&s);
        // A rebuild holds the old and the new level, at most twice as wide,
        // on top of the history.
        let peak = PEAK.load(Relaxed) - base;
        assert!(
            peak <= 3 * largest,
            "{growth:?} {mode:?}: {peak} vs {largest}"
        );
        if mode == Mode::Turnstile {
            for i in 0..60_000 {
                s.remove_known(key(i)).unwrap();
                if i % 61 == 0 {
                    check(&s);
                }
            }
            check(&s);
            assert_eq!(s.stats(), empty);
        } else {
            s.clear().unwrap();
            check(&s);
            assert_eq!(s.stats(), empty);
        }
        drop(s);
        assert_eq!(LIVE.load(Relaxed), base);
    }
}
