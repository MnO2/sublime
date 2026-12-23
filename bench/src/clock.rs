//! Timing on a machine that is doing other things as well.

use std::hint::black_box;
use std::time::{Duration, Instant};

/// CPU time of the calling thread. Leaves out time spent waiting for a core,
/// but not the effect of slower cores or shared caches.
pub fn cpu() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid place for the result.
    let code = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(code, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

/// CPU time of a fixed piece of register-only work, about a millisecond.
fn spin() -> f64 {
    let start = cpu();
    let mut x = black_box(1_u64);
    for _ in 0..500_000 {
        x = x.wrapping_mul(0x9e3779b97f4a7c15) ^ (x >> 29);
    }
    black_box(x);
    (cpu() - start).as_secs_f64()
}

/// Judges how disturbed a measurement was, without looking at its result.
pub struct Judge {
    best: f64,
}

pub struct Noise {
    /// CPU time over elapsed time. One means that the thread never waited.
    pub share: f64,
    /// How much slower the fixed work ran than its best, for example on an
    /// efficiency core.
    pub slowdown: f64,
}

impl Noise {
    pub fn quiet(&self) -> bool {
        self.share > 0.97 && self.slowdown < 1.05
    }
}

impl Judge {
    pub fn new() -> Self {
        let best = (0..200).map(|_| spin()).fold(f64::MAX, f64::min);
        Self { best }
    }

    pub fn watch<T>(&mut self, work: impl FnOnce() -> T) -> (T, Noise) {
        let mut spins: Vec<f64> = (0..5).map(|_| spin()).collect();
        let (wall, start) = (Instant::now(), cpu());
        let result = work();
        let share = (cpu() - start).as_secs_f64() / wall.elapsed().as_secs_f64();
        spins.extend((0..5).map(|_| spin()));
        spins.sort_by(f64::total_cmp);
        self.best = self.best.min(spins[0]);
        let slowdown = spins[5] / self.best;
        (result, Noise { share, slowdown })
    }

    /// Repeats `work` until a run was quiet, at most `tries` times, and
    /// otherwise returns the run that waited least.
    pub fn patient<T>(&mut self, tries: usize, mut work: impl FnMut() -> T) -> (T, Noise) {
        let mut kept: Option<(T, Noise)> = None;
        for _ in 0..tries {
            let run = self.watch(&mut work);
            let quiet = run.1.quiet();
            if quiet || kept.as_ref().is_none_or(|k| run.1.share > k.1.share) {
                kept = Some(run);
            }
            if quiet {
                break;
            }
        }
        kept.expect("at least one try")
    }
}
