/// Number of chips in one millisecond of GPS L1 C/A code.
pub const CA_CODE_LENGTH: usize = 1023;

/// Bipolar chips in transmission order, with code bit 0 mapped to +1.
pub type CaCode = [i8; CA_CODE_LENGTH];

// G2 phase selection, IS-GPS-200N Table 3-Ia. Stage numbering starts at one.
const G2_TAPS: [[u8; 2]; 32] = [
    [2, 6],
    [3, 7],
    [4, 8],
    [5, 9],
    [1, 9],
    [2, 10],
    [1, 8],
    [2, 9],
    [3, 10],
    [2, 3],
    [3, 4],
    [5, 6],
    [6, 7],
    [7, 8],
    [8, 9],
    [9, 10],
    [1, 4],
    [2, 5],
    [3, 6],
    [4, 7],
    [5, 8],
    [6, 9],
    [1, 3],
    [4, 6],
    [5, 7],
    [6, 8],
    [7, 9],
    [8, 10],
    [1, 6],
    [2, 7],
    [3, 8],
    [4, 9],
];

/// Generate one period of the GPS L1 C/A code for PRNs 1 through 32.
pub fn ca_code(prn: u8) -> Option<CaCode> {
    let &[tap_a, tap_b] = G2_TAPS.get(usize::from(prn.checked_sub(1)?))?;
    let mut g1 = 0x3ff;
    let mut g2 = 0x3ff;
    let mut code = [0; CA_CODE_LENGTH];

    for chip in &mut code {
        let bit = stage(g1, 10) ^ stage(g2, tap_a) ^ stage(g2, tap_b);
        *chip = 1 - 2 * bit as i8;
        let g1_input = stage(g1, 3) ^ stage(g1, 10);
        let g2_input = stage(g2, 2)
            ^ stage(g2, 3)
            ^ stage(g2, 6)
            ^ stage(g2, 8)
            ^ stage(g2, 9)
            ^ stage(g2, 10);
        g1 = ((g1 << 1) | g1_input) & 0x3ff;
        g2 = ((g2 << 1) | g2_input) & 0x3ff;
    }
    Some(code)
}

fn stage(register: u16, number: u8) -> u16 {
    (register >> (number - 1)) & 1
}
