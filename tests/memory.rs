//! Compares the reported sizes with what the allocator hands out.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use sublime::{Config, Growth, Mode, SublimeCms};

struct Counting;

// Per thread, because the test harness allocates and frees on its own thread
// while the test runs. Wrapping, because memory can be freed on another thread.
thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

fn grow(size: usize) {
    let live = LIVE.get().wrapping_add(size);
    LIVE.set(live);
    PEAK.set(PEAK.get().max(live));
}

fn shrink(size: usize) {
    LIVE.set(LIVE.get().wrapping_sub(size));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        shrink(layout.size());
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Old and new block can exist at the same time.
        grow(size);
        shrink(layout.size());
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn reported_bytes_match_the_allocator() {
    for (growth, mode) in [
        (Growth::Sqrt { first: 256 }, Mode::Turnstile),
        (Growth::Linear { first: 100 }, Mode::Turnstile),
        (Growth::Linear { first: 100 }, Mode::InsertOnly),
        (Growth::Fixed, Mode::Turnstile),
    ] {
        let base = LIVE.get();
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
            let live = LIVE.get() - base;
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
        PEAK.set(LIVE.get());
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
        let peak = PEAK.get() - base;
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
        assert_eq!(LIVE.get(), base);
    }
}
