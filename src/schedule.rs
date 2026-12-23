//! Expansion and contraction thresholds.

use crate::Growth;

/// One past the largest representable count. Acts as "never".
const NEVER: u128 = 1 << 64;

/// Largest number of items level `level` may hold.
pub(crate) fn capacity(growth: Growth, level: usize) -> u128 {
    let (first, bits_per_level) = match growth {
        Growth::Fixed => return NEVER,
        Growth::Sqrt { first } => (first, 2),
        Growth::Linear { first } => (first, 1),
    };
    let factor = level
        .checked_mul(bits_per_level)
        .and_then(|bits| u32::try_from(bits).ok())
        .and_then(|bits| 1_u128.checked_shl(bits));
    factor
        .and_then(|f| f.checked_mul(u128::from(first)))
        .map_or(NEVER, |t| t.min(NEVER))
}

/// A level contracts once fewer than this many items remain. Zero for level 0.
pub(crate) fn contract_below(growth: Growth, level: usize) -> u128 {
    if level == 0 || growth == Growth::Fixed {
        return 0;
    }
    let previous = capacity(growth, level - 1);
    let before = if level == 1 {
        0
    } else {
        capacity(growth, level - 2)
    };
    (previous + before) / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICIES: [Growth; 9] = [
        Growth::Fixed,
        Growth::Sqrt { first: 2 },
        Growth::Sqrt { first: 3 },
        Growth::Sqrt { first: 64 },
        Growth::Sqrt { first: u64::MAX },
        Growth::Linear { first: 2 },
        Growth::Linear { first: 7 },
        Growth::Linear {
            first: u64::MAX / 2 + 1,
        },
        Growth::Linear {
            first: u64::MAX - 1,
        },
    ];

    #[test]
    fn worked_example() {
        let g = Growth::Sqrt { first: 64 };
        assert_eq!([0, 1, 2].map(|j| capacity(g, j)), [64, 256, 1024]);
        assert_eq!([0, 1, 2].map(|j| contract_below(g, j)), [0, 32, 160]);
    }

    #[test]
    fn saturates_at_the_sentinel() {
        for g in POLICIES {
            for level in [31, 63, 64, 65, 200, usize::MAX] {
                let t = capacity(g, level);
                assert!(t <= NEVER);
                if level >= 64 {
                    assert_eq!(t, NEVER);
                }
            }
        }
    }

    #[test]
    fn single_step_and_no_ping_pong() {
        for g in POLICIES.into_iter().skip(1) {
            for level in 0..70 {
                let top = capacity(g, level);
                if top == NEVER {
                    break;
                }
                // Growing at top + 1 lands in a level that accepts it and
                // deleting right away does not contract.
                assert!(top < capacity(g, level + 1));
                assert!(top >= contract_below(g, level + 1));
                if level > 0 {
                    let low = contract_below(g, level);
                    // Contracting leaves room for the next insertion and does
                    // not immediately contract again.
                    assert!(low <= capacity(g, level - 1));
                    assert!(low > contract_below(g, level - 1));
                }
            }
        }
    }
}
