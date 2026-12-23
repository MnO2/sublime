#[path = "../harness/model.rs"]
mod model;
use sublime::{Config, Growth, Mode, SublimeCms};
fn make() -> SublimeCms {
    SublimeCms::new(Config {
        width: 16,
        depth: 3,
        seed: 7,
        growth: Growth::Sqrt { first: 64 },
        mode: Mode::Turnstile,
    })
    .unwrap()
}
#[test]
fn candidate_contract() {
    let mut s = make();
    let mut m = model::Dense::new();
    let mut f = [0u64; 128];
    assert!(s.remove_known(1).is_err());
    for (i, (add, x)) in model::stream().into_iter().enumerate() {
        let old = m.w;
        if add {
            s.insert(x).unwrap();
            f[x as usize] += 1;
        } else {
            s.remove_known(x).unwrap();
            f[x as usize] -= 1;
        }
        m.step(x, add);
        assert_eq!((s.total(), s.width()), (m.n, m.w));
        assert_eq!(s.estimate(x), m.estimate(x), "op {i}");
        if old != m.w || i % 127 == 0 || m.n == 0 {
            s.validate().unwrap();
            for k in 0..160 {
                let v = s.estimate(k);
                assert_eq!(v, m.estimate(k), "op {i} key {k}");
                assert!(v >= f.get(k as usize).copied().unwrap_or_default());
            }
        }
    }
    assert_eq!(s.total(), 0);
    assert_eq!(s.width(), 16);
    assert!(SublimeCms::new(Config {
        width: 17,
        depth: 3,
        seed: 7,
        growth: Growth::Fixed,
        mode: Mode::InsertOnly
    })
    .is_err());
    let mut t = SublimeCms::new(Config {
        width: 64,
        depth: 3,
        seed: 7,
        growth: Growth::Fixed,
        mode: Mode::InsertOnly,
    })
    .unwrap();
    for _ in 0..10000 {
        t.insert(99).unwrap();
    }
    assert!(t.remove_known(99).is_err());
    assert_eq!(t.estimate(99), 10000);
    t.validate().unwrap();
}

#[test]
fn regrowth_contract() {
    let mut s = make();
    let mut m = model::Dense::new();
    let mut f = [0_u64; 37];
    for (phase, target) in [257, 159, 302, 31, 65, 32, 85, 1].into_iter().enumerate() {
        while m.n != target {
            let add = m.n < target;
            let mut x = (m.n as usize * 23 + phase) % 37;
            while !add && f[x] == 0 {
                x = (x + 1) % 37;
            }
            if add {
                f[x] += 1;
                s.insert(x as u64).unwrap();
            } else {
                f[x] -= 1;
                s.remove_known(x as u64).unwrap();
            }
            m.step(x as u64, add);
            assert_eq!((s.width(), s.total()), (m.w, m.n));
        }
        for k in 0..64 {
            assert_eq!(s.estimate(k), m.estimate(k));
        }
        s.validate().unwrap();
    }
}
