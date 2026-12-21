use pseudorange_core::{CA_CODE_LENGTH, CaCode, ca_code};

// IS-GPS-200N Table 3-Ia, sheets 1 and 2, first C/A chips column.
const FIRST_TEN: [u16; 32] = [
    0o1440, 0o1620, 0o1710, 0o1744, 0o1133, 0o1455, 0o1131, 0o1454, 0o1626, 0o1504, 0o1642, 0o1750,
    0o1764, 0o1772, 0o1775, 0o1776, 0o1156, 0o1467, 0o1633, 0o1715, 0o1746, 0o1763, 0o1063, 0o1706,
    0o1743, 0o1761, 0o1770, 0o1774, 0o1127, 0o1453, 0o1625, 0o1712,
];

#[test]
fn first_ten_chips_match_is_gps_200n_for_all_32_prns() {
    for (index, expected) in FIRST_TEN.into_iter().enumerate() {
        let prn = (index + 1) as u8;
        let code = ca_code(prn).unwrap();
        let prefix = code[..10]
            .iter()
            .fold(0, |bits, &chip| (bits << 1) | u16::from(chip < 0));
        assert_eq!(prefix, expected, "PRN {prn}: got {prefix:04o}");
        assert!(code.iter().all(|&chip| matches!(chip, -1 | 1)));
    }
}

#[test]
fn rejects_prns_outside_scope() {
    for prn in [0, 33, u8::MAX] {
        assert!(ca_code(prn).is_none(), "PRN {prn}");
    }
}

#[test]
fn periodic_correlations_meet_gold_code_bounds() {
    let codes: Vec<CaCode> = (1..=32).map(|prn| ca_code(prn).unwrap()).collect();
    for (left, a) in codes.iter().enumerate() {
        assert_eq!(circular_correlation(a, a, 0), CA_CODE_LENGTH as i32);
        for (right, b) in codes.iter().enumerate().skip(left) {
            // C(a,b,lag) = C(b,a,-lag), so testing one order covers both.
            let first_lag = usize::from(left == right);
            for lag in first_lag..CA_CODE_LENGTH {
                let correlation = circular_correlation(a, b, lag);
                assert!(
                    matches!(correlation, -65 | -1 | 63),
                    "PRNs {} and {}, lag {lag}: correlation {correlation}",
                    left + 1,
                    right + 1,
                );
            }
        }
    }
}

fn circular_correlation(left: &CaCode, right: &CaCode, lag: usize) -> i32 {
    let (before, after) = right.split_at(lag);
    left.iter()
        .zip(after.iter().chain(before))
        .map(|(&a, &b)| i32::from(a * b))
        .sum()
}
