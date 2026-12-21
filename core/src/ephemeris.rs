//! Navigation parameter fields in parity-checked GPS LNAV frames.

use crate::{BroadcastEphemeris, Ionosphere, LnavFrame, resolve_gps_week, wrap_week};
use std::f64::consts::PI;

#[derive(Default)]
pub struct EphemerisDecoder {
    frames: [Option<LnavFrame>; 3],
}

impl EphemerisDecoder {
    /// Retain issue-consistent clock and ephemeris frames for one satellite.
    pub fn push(
        &mut self,
        prn: u8,
        frame: LnavFrame,
        reference_week: i32,
    ) -> Option<BroadcastEphemeris> {
        if !(1..=3).contains(&frame.id) || !(1..=32).contains(&prn) {
            return None;
        }
        self.frames[usize::from(frame.id - 1)] = Some(frame);
        let [Some(clock), Some(first), Some(second)] = self.frames else {
            return None;
        };
        if [clock, first, second].iter().any(|part| {
            wrap_week(f64::from(part.next_tow_seconds) - f64::from(frame.next_tow_seconds)).abs()
                > 90.0
        }) {
            return None;
        }
        let [_, _, c3, _, _, _, c7, c8, c9, c10] = clock.words;
        let [_, _, a3, a4, a5, a6, a7, a8, a9, a10] = first.words;
        let [_, _, b3, b4, b5, b6, b7, b8, b9, b10] = second.words;
        let iodc = ((c3 & 3) << 8 | (c8 >> 16)) as u16;
        let iode = (a3 >> 16) as u8;
        if iodc as u8 != iode || (b10 >> 16) as u8 != iode {
            return None;
        }
        let week = resolve_gps_week((c3 >> 14) as u16, reference_week)?;
        Some(BroadcastEphemeris {
            prn,
            week,
            toe: f64::from(a10 >> 8) * 16.0,
            toc: f64::from(c8 & 0xffff) * 16.0,
            iode,
            iodc,
            health: ((c3 >> 2) & 63) as u8,
            tgd: scaled(c7, 8, -31),
            af0: scaled(c10 >> 2, 22, -31),
            af1: scaled(c9, 16, -43),
            af2: scaled(c9 >> 16, 8, -55),
            crs: scaled(a3, 16, -5),
            delta_n: PI * scaled(a4 >> 8, 16, -43),
            mean_anomaly: PI * scaled(wide(a4, a5), 32, -31),
            cuc: scaled(a6 >> 8, 16, -29),
            eccentricity: f64::from(wide(a6, a7)) * 2_f64.powi(-33),
            cus: scaled(a8 >> 8, 16, -29),
            sqrt_a: f64::from(wide(a8, a9)) * 2_f64.powi(-19),
            cic: scaled(b3 >> 8, 16, -29),
            ascending_node: PI * scaled(wide(b3, b4), 32, -31),
            cis: scaled(b5 >> 8, 16, -29),
            inclination: PI * scaled(wide(b5, b6), 32, -31),
            crc: scaled(b7 >> 8, 16, -5),
            argument_perigee: PI * scaled(wide(b7, b8), 32, -31),
            node_rate: PI * scaled(b9, 24, -43),
            inclination_rate: PI * scaled(b10 >> 2, 14, -43),
        })
    }
}

/// GPS LNAV subframe 4, page 18 Klobuchar coefficients.
pub fn decode_ionosphere(frame: &LnavFrame) -> Option<Ionosphere> {
    let [_, _, w3, w4, w5, ..] = frame.words;
    if frame.id != 4 || (w3 >> 16) & 63 != 56 {
        return None;
    }
    Some(Ionosphere {
        alpha: [
            scaled(w3 >> 8, 8, -30),
            scaled(w3, 8, -27),
            scaled(w4 >> 16, 8, -24),
            scaled(w4 >> 8, 8, -24),
        ],
        beta: [
            scaled(w4, 8, 11),
            scaled(w5 >> 16, 8, 14),
            scaled(w5 >> 8, 8, 16),
            scaled(w5, 8, 16),
        ],
    })
}

fn wide(high: u32, low: u32) -> u32 {
    ((high & 0xff) << 24) | low
}

fn scaled(word: u32, bits: u32, power: i32) -> f64 {
    let shift = 32 - bits;
    let signed = ((word << shift) as i32) >> shift;
    f64::from(signed) * 2_f64.powi(power)
}

/// Coarse orbit and clock data from an ordinary LNAV almanac page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Almanac {
    pub prn: u8,
    pub health: u8,
    pub toa: f64,
    pub eccentricity: f64,
    pub inclination: f64,
    pub node_rate: f64,
    pub sqrt_a: f64,
    pub ascending_node: f64,
    pub argument_perigee: f64,
    pub mean_anomaly: f64,
    pub af0: f64,
    pub af1: f64,
}

pub fn decode_almanac(frame: &LnavFrame) -> Option<Almanac> {
    let [_, _, w3, w4, w5, w6, w7, w8, w9, w10] = frame.words;
    let prn = ((w3 >> 16) & 63) as u8;
    if !matches!(frame.id, 4 | 5) || w3 >> 22 != 1 || !(1..=32).contains(&prn) {
        return None;
    }
    let sqrt_a = f64::from(w6) * 2_f64.powi(-11);
    let toa = f64::from(w4 >> 16) * 4096.0;
    if !(2530.0..8192.0).contains(&sqrt_a) || toa >= crate::GPS_WEEK_SECONDS {
        return None;
    }
    Some(Almanac {
        prn,
        health: w5 as u8,
        toa,
        eccentricity: f64::from(w3 & 0xffff) * 2_f64.powi(-21),
        inclination: PI * (0.30 + scaled(w4, 16, -19)),
        node_rate: PI * scaled(w5 >> 8, 16, -38),
        sqrt_a,
        ascending_node: PI * scaled(w7, 24, -23),
        argument_perigee: PI * scaled(w8, 24, -23),
        mean_anomaly: PI * scaled(w9, 24, -23),
        af0: scaled(((w10 >> 16) << 3) | ((w10 >> 2) & 7), 11, -20),
        af1: scaled(w10 >> 5, 11, -38),
    })
}
