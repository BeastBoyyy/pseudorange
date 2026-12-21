use pseudorange_core::{EphemerisDecoder, LnavFrame, RinexNav, decode_almanac, decode_ionosphere};

fn frame(id: u8, words: [u32; 10]) -> LnavFrame {
    LnavFrame {
        id,
        next_tow_seconds: 3600 + 6 * u32::from(id),
        end_sample: 0.0,
        words,
    }
}

#[test]
fn lnav_and_rinex_agree_on_quantized_fields() {
    let clock = frame(
        1,
        [
            0,
            0,
            (155 << 14) | 1,
            0,
            0,
            0,
            252,
            (73 << 16) | 225,
            65528,
            64,
        ],
    );
    let orbit_1 = frame(
        2,
        [
            0,
            0,
            (73 << 16) | 65520,
            1024,
            4096,
            0,
            1 << 23,
            0xa1,
            0,
            225 << 8,
        ],
    );
    let orbit_2 = frame(
        3,
        [
            0,
            0,
            0xffff01,
            0,
            0,
            1 << 23,
            0,
            4096,
            0xfffffc,
            (73 << 16) | 4,
        ],
    );
    let mut decoder = EphemerisDecoder::default();
    assert!(decoder.push(12, clock, 2203).is_none());
    assert!(decoder.push(12, orbit_1, 2203).is_none());
    let mut mismatch = orbit_2;
    mismatch.words[9] += 1 << 16;
    assert!(decoder.push(12, mismatch, 2203).is_none());
    let decoded = decoder.push(12, orbit_2, 2203).unwrap();

    let pi = std::f64::consts::PI;
    let clock_fields = [16.0 * 2_f64.powi(-31), -8.0 * 2_f64.powi(-43), 0.0];
    let rows = [
        [
            73.0,
            -0.5,
            4.0 * pi * 2_f64.powi(-43),
            pi * 4096.0 * 2_f64.powi(-31),
        ],
        [0.0, 2_f64.powi(-10), 0.0, 5152.0],
        [3600.0, -2_f64.powi(-29), pi / 128.0, 0.0],
        [
            pi / 256.0,
            0.0,
            pi * 4096.0 * 2_f64.powi(-31),
            -4.0 * pi * 2_f64.powi(-43),
        ],
        [pi * 2_f64.powi(-43), 1.0, 2203.0, 0.0],
        [2.0, 0.0, -4.0 * 2_f64.powi(-31), 329.0],
        [3600.0, 4.0, 0.0, 0.0],
    ];
    for (legacy, header) in [
        (true, "     2.11           N: GPS NAV DATA"),
        (false, "     3.04           N: GNSS NAV DATA    M: MIXED"),
    ] {
        let mut text = format!("{header:<60}RINEX VERSION / TYPE\n{:60}END OF HEADER\n", "");
        let epoch = if legacy {
            "12 22  3 27  1  0  0.0"
        } else {
            "G12 2022 03 27 01 00 00"
        };
        text.push_str(epoch);
        for value in clock_fields {
            text.push_str(&format!("{value:19.12E}"));
        }
        text.push('\n');
        for row in rows {
            text.push_str(if legacy { "   " } else { "    " });
            for value in row {
                text.push_str(&format!("{value:19.12E}").replace('E', "D"));
            }
            text.push('\n');
        }
        let parsed = RinexNav::parse(&text).unwrap();
        let from_rinex = parsed.ephemeris(12, 2203, 3610.0).unwrap();
        assert_eq!(from_rinex.week, decoded.week);
        assert_eq!(from_rinex.iodc, decoded.iodc);
        assert_eq!(from_rinex.toc, decoded.toc);
        assert_eq!(from_rinex.toe, decoded.toe);
        assert_eq!(from_rinex.sqrt_a, decoded.sqrt_a);
        let state = decoded.state_at(3610.0);
        let reference = from_rinex.state_at(3610.0);
        for (position, expected) in state.ecef_m.into_iter().zip(reference.ecef_m) {
            assert!(
                (position - expected).abs() < 0.001,
                "{state:?} {reference:?}"
            );
        }
        assert!((state.clock_bias_s - reference.clock_bias_s).abs() < 1e-15);
    }
}

#[test]
fn decodes_ionosphere_and_almanac_page_fields() {
    let frame_4 = frame(
        4,
        [0, 0, (56 << 16) | 0xff02, 0x03fc05, 0xfa0708, 0, 0, 0, 0, 0],
    );
    let ionosphere = decode_ionosphere(&frame_4).unwrap();
    assert_eq!(
        ionosphere.alpha,
        [
            -2_f64.powi(-30),
            2_f64.powi(-26),
            3.0 * 2_f64.powi(-24),
            -2_f64.powi(-22)
        ]
    );
    assert_eq!(ionosphere.beta, [10240.0, -98304.0, 458752.0, 524288.0]);
    let frame_5 = frame(
        5,
        [
            0,
            0,
            (1 << 22) | (13 << 16) | 32,
            0x040002,
            0xfffe03,
            5152 << 11,
            0,
            0,
            0,
            0x1003e8,
        ],
    );
    let almanac = decode_almanac(&frame_5).unwrap();
    assert_eq!(almanac.prn, 13);
    assert_eq!(almanac.health, 3);
    assert_eq!(almanac.toa, 16384.0);
    assert_eq!(almanac.sqrt_a, 5152.0);
    assert_eq!(almanac.af0, 130.0 * 2_f64.powi(-20));
    assert_eq!(almanac.af1, 31.0 * 2_f64.powi(-38));
}
