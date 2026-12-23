mod model;
use std::{hint::black_box, time::Instant};
#[cfg(candidate)]
use sublime::{Config, Growth, Mode, SublimeCms};
fn main() {
    println!("kind,n,width,distinct,aae,max_error,insert_ns,query_ns,active_cells");
    for case in 0..3 {
        let n = 100000usize;
        let xs: Vec<_> = (0..n as u64)
            .map(|i| match case {
                0 => i % 4096,
                1 if i % 10 < 9 => 0,
                1 => i % 4096,
                _ if i < 50000 => i % 64,
                _ => 64 + i % 4032,
            })
            .collect();
        let mut exact = [0u64; 4096];
        for &x in &xs {
            exact[x as usize] += 1;
        }
        #[cfg(candidate)]
        let mut m = SublimeCms::new(Config {
            width: 16,
            depth: 3,
            seed: 7,
            growth: Growth::Sqrt { first: 64 },
            mode: Mode::Turnstile,
        })
        .unwrap();
        #[cfg(not(candidate))]
        let mut m = model::Dense::new();
        let t = Instant::now();
        for &x in &xs {
            #[cfg(candidate)]
            m.insert(black_box(x)).unwrap();
            #[cfg(not(candidate))]
            m.step(black_box(x), true);
        }
        let ns = t.elapsed().as_nanos() / n as u128;
        let mut sum = 0;
        let mut max = 0;
        let mut count = 0;
        for (i, &true_count) in exact.iter().enumerate() {
            if true_count == 0 {
                continue;
            }
            let e = m
                .estimate(i as u64)
                .checked_sub(true_count)
                .expect("undercount");
            sum += e;
            max = max.max(e);
            count += 1;
        }
        let t = Instant::now();
        for &x in &xs {
            black_box(m.estimate(black_box(x)));
        }
        let q = t.elapsed().as_nanos() / n as u128;
        #[cfg(candidate)]
        let w = m.width();
        #[cfg(not(candidate))]
        let w = m.w;
        println!(
            "{case},{n},{w},{count},{:.8},{max},{ns},{q},{}",
            sum as f64 / count as f64,
            3 * w
        );
    }
}
