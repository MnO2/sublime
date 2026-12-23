//! Fixed against adaptive chunk layouts over skew, with exactly 2^20
//! counters. `cargo run --release --example layouts -- <items>`
#![allow(dead_code)]

include!("internals.in");
#[path = "../src/clock.rs"]
mod clock;
#[path = "../../src/testing/oracle.rs"]
mod oracle;
#[path = "../../src/testing/workload.rs"]
mod workload;

use std::hint::black_box;
use vale::layout::Layout;
use vale::tune::Tuner;

fn main() {
    let n: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    println!(
        "workload,n,depth,variant,stub_bits,counters_per_chunk,tail_chunks,active_bytes,\
bits_per_counter,update_ns,query_ns,cpu_share,slowdown,quiet"
    );
    let mut judge = clock::Judge::new();
    for step in 0..9 {
        let exponent = f64::from(step) * 0.4;
        let zipf = workload::Zipf::new(1_000_000, exponent);
        let mut rng = oracle::Rng::new(3);
        let keys: Vec<u64> = (0..n).map(|_| zipf.sample(&mut rng)).collect();
        for depth in [1, 4] {
            // `untouched` never leaves the default layout unless tails force
            // it; `retuned` also asks for tuning once, halfway.
            for variant in ["c64-s6", "c64-s5", "untouched", "retuned"] {
                let ((s, update, query), noise) = judge.patient(4, || {
                    let mut s = SublimeCms::new(Config {
                        width: (1 << 20) / depth,
                        depth,
                        seed: 7,
                        growth: Growth::Fixed,
                        mode: Mode::InsertOnly,
                    })
                    .unwrap();
                    let fixed = variant.starts_with("c64");
                    if variant == "c64-s6" {
                        s.active = s.active.repacked(Layout::new(64, 6).unwrap()).unwrap();
                    }
                    let start = clock::cpu();
                    for (i, part) in keys.chunks(1000).enumerate() {
                        if fixed {
                            // A new tuner waits for more than 1000 updates.
                            s.tuner = Tuner::new(&s.active);
                        }
                        if variant == "retuned" && i == n / 2000 {
                            s.retune().unwrap();
                        }
                        for &key in part {
                            s.insert(black_box(key)).unwrap();
                        }
                    }
                    let update = (clock::cpu() - start).as_secs_f64() * 1e9 / n as f64;
                    let start = clock::cpu();
                    for &key in &keys {
                        black_box(s.estimate(black_box(key)));
                    }
                    let query = (clock::cpu() - start).as_secs_f64() * 1e9 / n as f64;
                    (s, update, query)
                });
                let t = s.stats();
                println!(
                    "zipf{exponent:.1},{n},{depth},{variant},{},{},{},{},{:.3},{update:.1},{query:.1},{:.3},{:.3},{}",
                    t.stub_bits,
                    t.counters_per_chunk,
                    t.tail_chunks,
                    t.active_bytes,
                    t.active_bytes as f64 * 8.0 / (1 << 20) as f64,
                    noise.share,
                    noise.slowdown,
                    u8::from(noise.quiet())
                );
            }
        }
    }
}
