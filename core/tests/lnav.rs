use pseudorange_core::{
    BitSynchronizer, LnavDecoder, TimedBit, decode_lnav_word, resolve_gps_week,
};

// Generated directly from the six IS-GPS-200N Table 20-XIV equations, with
// preceding D29=1 and D30=0. The ninth word's transmitted data is complemented.
const DATA: [u32; 10] = [
    0x8b62ce, 0xc4df88, 0xb2f0c2, 0x123456, 0x654321, 0xabbaba, 0x989876, 0xabcd01, 0xffecc1,
    0x219265,
];
const RAW: [u32; 10] = [
    0x22d8b39a, 0x3137e23e, 0x2cbc30a2, 0x048d15a8, 0x1950c84d, 0x15115173, 0x19d9e24d, 0x150cbf85,
    0x0004cfb1, 0x379b66b3,
];

#[test]
fn validates_chained_parity_and_rejects_every_single_bit_error() {
    let mut prior = 0b10;
    for (raw, expected) in RAW.into_iter().zip(DATA) {
        assert_eq!(decode_lnav_word(raw, prior), Some(expected));
        for bit in 0..30 {
            assert_eq!(decode_lnav_word(raw ^ (1 << bit), prior), None);
        }
        prior = (raw & 3) as u8;
    }
}

#[test]
fn decodes_subframe_with_both_carrier_polarities_and_rejects_bad_payload() {
    for polarity in [false, true] {
        let mut decoder = LnavDecoder::default();
        decoder.push(TimedBit {
            value: false,
            end_sample: 0.0,
        });
        let mut decoded = None;
        for (index, bit) in word_bits().enumerate() {
            decoded = decoded.or_else(|| {
                decoder.push(TimedBit {
                    value: bit ^ polarity,
                    end_sample: (index + 1) as f64 * 80_000.0,
                })
            });
        }
        let frame = decoded.unwrap();
        assert_eq!(frame.id, 2);
        assert_eq!(frame.next_tow_seconds, 604_794);
        assert_eq!(frame.start_tow_seconds(), 604_788);
        assert_eq!(frame.end_sample, 24_000_000.0);
        assert_eq!(frame.words, DATA);
    }

    let mut decoder = LnavDecoder::default();
    for (index, bit) in word_bits().enumerate() {
        assert!(
            decoder
                .push(TimedBit {
                    value: bit ^ (index == 120),
                    end_sample: index as f64,
                })
                .is_none()
        );
    }
}

#[test]
fn resolves_week_rollover_against_an_explicit_reference() {
    assert_eq!(resolve_gps_week(1023, 2049), Some(2047));
    assert_eq!(resolve_gps_week(0, 2047), Some(2048));
    assert_eq!(resolve_gps_week(234, 2281), Some(2282));
    assert_eq!(resolve_gps_week(1024, 2048), None);
    assert_eq!(resolve_gps_week(0, -1), None);
}

#[test]
fn bit_synchronizer_recovers_unknown_epoch_offset_and_replays_startup() {
    let mut sync = BitSynchronizer::default();
    let mut bits = Vec::new();
    let offset = 11;
    let symbol = |n: usize| n.wrapping_mul(0xc76c593e).count_ones() % 2 == 1;
    for ms in 0..700 {
        let index = (ms + offset) / 20;
        let amplitude = if symbol(index) { -1.0 } else { 1.0 };
        let noise = ((ms * 71 % 19) as f32 - 9.0) * 0.05;
        sync.push(amplitude + noise, (ms + 1) as f64 * 4_000.0, &mut bits);
    }
    assert_eq!(bits.len(), 34);
    for (i, bit) in bits.iter().enumerate() {
        assert_eq!(bit.value, symbol(i + 1));
        assert_eq!(bit.end_sample, ((i + 2) * 20 - offset) as f64 * 4_000.0);
    }
}

fn word_bits() -> impl Iterator<Item = bool> {
    RAW.into_iter()
        .flat_map(|word| (0..30).rev().map(move |index| word & (1 << index) != 0))
}

#[test]
fn synchronizer_waits_through_a_long_constant_symbol_run() {
    let mut sync = BitSynchronizer::default();
    let mut bits = Vec::new();
    let offset = 7;
    let constant_symbols = 85;
    let symbol = |n: usize| n >= constant_symbols && n % 2 == 1;
    for ms in 0..1650 {
        let amplitude = 1.0 + ((ms * 41 % 57) as f32 - 28.0) * 0.004;
        sync.push(amplitude, (ms + 1) as f64 * 4_000.0, &mut bits);
    }
    assert!(bits.is_empty());
    for ms in 1650..2000 {
        let value = if symbol((ms + offset) / 20) {
            -1.0
        } else {
            1.0
        };
        sync.push(value, (ms + 1) as f64 * 4_000.0, &mut bits);
    }
    assert!(!bits.is_empty());
    for (i, bit) in bits.iter().enumerate() {
        assert_eq!(bit.value, symbol(i + 1));
        assert_eq!(bit.end_sample, ((i + 2) * 20 - offset) as f64 * 4_000.0);
    }
}
