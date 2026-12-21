use pseudorange_core::{
    BroadcastEphemeris, GPS_WEEK_SECONDS, Ionosphere, RinexNav, encode_lnav_word,
};
use std::f64::consts::PI;

pub(crate) fn nav_bit(
    ephemeris: BroadcastEphemeris,
    ionosphere: Option<Ionosphere>,
    symbol: i64,
) -> f32 {
    let symbols_per_week = (GPS_WEEK_SECONDS * 50.0) as i64;
    let week_symbol = symbol.rem_euclid(symbols_per_week);
    let subframe = week_symbol / 300;
    let position = (week_symbol % 300) as usize;
    let words = subframe_words(ephemeris, ionosphere, subframe as u32);
    if (words[position / 30] >> (29 - position % 30)) & 1 == 0 {
        1.0
    } else {
        -1.0
    }
}

pub(crate) fn subframe_words(
    eph: BroadcastEphemeris,
    ionosphere: Option<Ionosphere>,
    subframe: u32,
) -> [u32; 10] {
    let mut data = [0; 10];
    data[0] = 0x8b0000;
    let id = subframe % 5 + 1;
    data[1] = (((subframe + 1) % 100_800) << 7) | (id << 2);
    match id {
        1 => {
            data[2] = ((eph.week as u32 & 1023) << 14)
                | (u32::from(eph.health) << 2)
                | (u32::from(eph.iodc) >> 8);
            data[6] = pack(eph.tgd, 8, -31);
            data[7] = ((u32::from(eph.iodc) & 255) << 16) | pack(eph.toc, 16, 4);
            data[8] = (pack(eph.af2, 8, -55) << 16) | pack(eph.af1, 16, -43);
            data[9] = pack(eph.af0, 22, -31) << 2;
        }
        2 => {
            data[2] = (u32::from(eph.iode) << 16) | pack(eph.crs, 16, -5);
            [data[3], data[4]] = split(
                pack(eph.delta_n / PI, 16, -43),
                pack(eph.mean_anomaly / PI, 32, -31),
            );
            [data[5], data[6]] = split(pack(eph.cuc, 16, -29), pack(eph.eccentricity, 32, -33));
            [data[7], data[8]] = split(pack(eph.cus, 16, -29), pack(eph.sqrt_a, 32, -19));
            data[9] = pack(eph.toe, 16, 4) << 8;
        }
        3 => {
            [data[2], data[3]] = split(
                pack(eph.cic, 16, -29),
                pack(eph.ascending_node / PI, 32, -31),
            );
            [data[4], data[5]] = split(pack(eph.cis, 16, -29), pack(eph.inclination / PI, 32, -31));
            [data[6], data[7]] = split(
                pack(eph.crc, 16, -5),
                pack(eph.argument_perigee / PI, 32, -31),
            );
            data[8] = pack(eph.node_rate / PI, 24, -43);
            data[9] = (u32::from(eph.iode) << 16) | (pack(eph.inclination_rate / PI, 14, -43) << 2);
        }
        4 => {
            if let Some(iono) = ionosphere {
                let [a0, a1, a2, a3] = iono.alpha;
                let [b0, b1, b2, b3] = iono.beta;
                data[2] = (1 << 22) | (56 << 16) | (pack(a0, 8, -30) << 8) | pack(a1, 8, -27);
                data[3] = (pack(a2, 8, -24) << 16) | (pack(a3, 8, -24) << 8) | pack(b0, 8, 11);
                data[4] = (pack(b1, 8, 14) << 16) | (pack(b2, 8, 16) << 8) | pack(b3, 8, 16);
            }
        }
        _ => {}
    }
    let mut prior = 0;
    let mut words = [0; 10];
    for (index, (word, content)) in words.iter_mut().zip(data).enumerate() {
        *word = if matches!(index, 1 | 9) {
            (0..4)
                .map(|adjustment| encode_lnav_word(content | adjustment, prior))
                .find(|word| word & 3 == 0)
                .unwrap()
        } else {
            encode_lnav_word(content, prior)
        };
        prior = (*word & 3) as u8;
    }
    words
}

fn pack(value: f64, bits: u32, scale: i32) -> u32 {
    (value.mul_add(2_f64.powi(-scale), 0.0).round() as i64 as u32) & (u32::MAX >> (32 - bits))
}

fn split(high: u32, value: u32) -> [u32; 2] {
    [(high << 8) | (value >> 24), value & 0xff_ffff]
}

pub(crate) fn select_satellites(
    nav: &RinexNav,
    week: i32,
    tow: f64,
    receiver: [f64; 3],
) -> Vec<(BroadcastEphemeris, f64)> {
    (1..=32)
        .filter_map(|prn| {
            let eph = *nav.ephemeris(prn, week, tow)?;
            let (sat, _) = eph.position_and_clock(tow - 0.075);
            let delta = std::array::from_fn(|axis| sat[axis] - receiver[axis]);
            let elevation_sin = dot(delta, receiver) / (norm(delta) * norm(receiver));
            (elevation_sin > 0.087).then_some((eph, elevation_sin))
        })
        .collect()
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
