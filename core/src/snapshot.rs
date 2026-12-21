//! Coarse-time GPS positioning from fractional code phases and RINEX aid.

use crate::position::{NormalEquations, dot, norm};
use crate::{
    AcquisitionConfig, AcquisitionError, AcquisitionPeak, CA_CODE_LENGTH, Fix, GPS_L1_HZ,
    GPS_WEEK_SECONDS, Observation, RinexNav, SPEED_OF_LIGHT, Sample, SatelliteState, acquire,
    ca_code, earth_rotation, solve_position,
};
use std::collections::HashSet;
use std::f64::consts::TAU;
use std::fmt;

#[derive(Debug)]
pub enum SnapshotError {
    Acquisition(AcquisitionError),
    InvalidTime,
    InsufficientSatellites,
    NoCoarsePosition,
    NoConsistentFix,
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Acquisition(error) => error.fmt(out),
            Self::InvalidTime => write!(out, "snapshot requires a GPS week and time of week"),
            Self::InsufficientSatellites => {
                write!(out, "snapshot requires five healthy acquired satellites")
            }
            Self::NoCoarsePosition => {
                write!(out, "could not obtain a coarse stationary Doppler position")
            }
            Self::NoConsistentFix => write!(out, "no plausible integer-millisecond assignment"),
        }
    }
}

impl std::error::Error for SnapshotError {}

pub struct SnapshotFix {
    pub fix: Fix,
    pub coarse_ecef_m: [f64; 3],
    pub peaks: Vec<AcquisitionPeak>,
}

/// Assume a stationary receiver for the Doppler-only initialization. Resolve
/// integer milliseconds using approximate GPS time and healthy ephemerides.
pub fn snapshot_position(
    samples: &[Sample],
    rate: f64,
    navigation: &RinexNav,
    week: i32,
    approximate_tow: f64,
    search: AcquisitionConfig,
) -> Result<SnapshotFix, SnapshotError> {
    if week < 0 || !(0.0..GPS_WEEK_SECONDS).contains(&approximate_tow) {
        return Err(SnapshotError::InvalidTime);
    }
    let candidates: Vec<_> = (1..=32)
        .filter(|&prn| navigation.ephemeris(prn, week, approximate_tow).is_some())
        .collect();
    if candidates.len() < 5 {
        return Err(SnapshotError::InsufficientSatellites);
    }
    let mut peaks = acquire(samples, rate, &candidates, search, None)
        .map_err(SnapshotError::Acquisition)?
        .detections;
    peaks.retain(|peak| peak.peak_to_mean >= 4.0);
    if peaks.len() < 5 {
        return Err(SnapshotError::InsufficientSatellites);
    }
    let required = search
        .required_samples(rate)
        .map_err(SnapshotError::Acquisition)?;
    for peak in &mut peaks {
        peak.doppler_hz = refine_doppler(&samples[..required], rate, *peak, search.periods);
    }
    let ephemerides: Vec<_> = peaks
        .iter()
        .map(|peak| {
            *navigation
                .ephemeris(peak.prn, week, approximate_tow)
                .unwrap()
        })
        .collect();
    let states: Vec<_> = ephemerides
        .iter()
        .map(|eph| eph.state_at(approximate_tow - 0.075))
        .collect();
    let coarse = doppler_position(&peaks, &states).ok_or(SnapshotError::NoCoarsePosition)?;

    let fractions: Vec<_> = peaks
        .iter()
        .map(|peak| -peak.code_delay_chips / CA_CODE_LENGTH as f64)
        .collect();
    let mut best: Option<(f64, f64, Vec<i64>, Fix)> = None;
    let mut unique = HashSet::new();
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let seed: [f64; 3] = std::array::from_fn(|axis| {
                    coarse[axis] + 95_000.0 * f64::from([x, y, z][axis])
                });
                let integers: Vec<_> = states
                    .iter()
                    .zip(&fractions)
                    .map(|(state, fraction)| {
                        let range =
                            norm(std::array::from_fn(|axis| state.ecef_m[axis] - seed[axis]));
                        let predicted =
                            approximate_tow - range / SPEED_OF_LIGHT + state.clock_bias_s;
                        (1000.0 * predicted - fraction).round() as i64
                    })
                    .collect();
                if !unique.insert(integers.clone()) {
                    continue;
                }
                let mut trial = |offset: f64| {
                    let observations: Vec<_> = ephemerides
                        .iter()
                        .zip(&peaks)
                        .zip(fractions.iter().zip(&integers))
                        .map(|((&ephemeris, peak), (&phase, &integer))| Observation {
                            ephemeris,
                            sv_tow_seconds: (integer as f64 + phase) / 1000.0 + offset,
                            doppler_hz: None,
                            // Normalize relative weights by correlation strength.
                            cn0_db_hz: 33.0 + 10.0 * peak.peak_to_mean.log10(),
                        })
                        .collect();
                    let Ok(fix) = solve_position(&observations, navigation.ionosphere, true) else {
                        return;
                    };
                    if !(-1000.0..=20_000.0).contains(&fix.geodetic.height_m)
                        || norm(std::array::from_fn(|axis| fix.ecef_m[axis] - coarse[axis]))
                            > 420_000.0
                    {
                        return;
                    }
                    let cost = fix
                        .residuals_m
                        .iter()
                        .map(|(_, residual)| residual.powi(2))
                        .sum::<f64>();
                    if best.as_ref().is_none_or(|(score, ..)| cost < *score) {
                        best = Some((cost, offset, integers.clone(), fix));
                    }
                };
                for step in -8..=8 {
                    trial(f64::from(step) * 0.25);
                }
            }
        }
    }
    let (_, mut offset, ints, mut fix) = best.ok_or(SnapshotError::NoConsistentFix)?;
    // Refine common coarse time. The integer code ambiguities stay fixed.
    for spacing in [0.05, 0.01, 0.002] {
        let mut best_cost = fix
            .residuals_m
            .iter()
            .map(|(_, residual)| residual.powi(2))
            .sum::<f64>();
        let center = offset;
        for step in [-2, -1, 1, 2] {
            let trial = center + f64::from(step) * spacing;
            let observations: Vec<_> = ephemerides
                .iter()
                .zip(&peaks)
                .zip(fractions.iter().zip(&ints))
                .map(|((&ephemeris, peak), (&phase, &integer))| Observation {
                    ephemeris,
                    sv_tow_seconds: (integer as f64 + phase) / 1000.0 + trial,
                    doppler_hz: None,
                    cn0_db_hz: 33.0 + 10.0 * peak.peak_to_mean.log10(),
                })
                .collect();
            if let Ok(solution) = solve_position(&observations, navigation.ionosphere, true) {
                let cost = solution
                    .residuals_m
                    .iter()
                    .map(|(_, residual)| residual.powi(2))
                    .sum::<f64>();
                if cost < best_cost {
                    best_cost = cost;
                    offset = trial;
                    fix = solution;
                }
            }
        }
    }
    Ok(SnapshotFix {
        fix,
        coarse_ecef_m: coarse,
        peaks,
    })
}

fn doppler_position(peaks: &[AcquisitionPeak], states: &[SatelliteState]) -> Option<[f64; 3]> {
    const SCALE: f64 = 100_000.0;
    let center = states.iter().fold([0.0; 3], |mut total, state| {
        for (axis, value) in total.iter_mut().enumerate() {
            *value += state.ecef_m[axis];
        }
        total
    });
    let mut position = center.map(|value| value * 6_370_000.0 / norm(center));
    let mut clock_rate = 0.0;
    for _ in 0..25 {
        let mut equations = NormalEquations::default();
        for (peak, state) in peaks.iter().zip(states) {
            let radius = norm(std::array::from_fn(|axis| {
                state.ecef_m[axis] - position[axis]
            }));
            let sat = earth_rotation(state.ecef_m, radius / SPEED_OF_LIGHT);
            let velocity = earth_rotation(state.velocity_mps, radius / SPEED_OF_LIGHT);
            let delta = std::array::from_fn(|axis| sat[axis] - position[axis]);
            let distance = norm(delta);
            let los = delta.map(|axis| axis / distance);
            let radial_rate = dot(los, velocity);
            let measured = -SPEED_OF_LIGHT / GPS_L1_HZ * peak.doppler_hz
                + SPEED_OF_LIGHT * state.clock_drift_sps;
            let [dx, dy, dz] = std::array::from_fn(|axis| {
                (radial_rate * los[axis] - velocity[axis]) / distance * SCALE
            });
            equations.add(
                [dx, dy, dz, 1.0],
                measured - radial_rate - clock_rate,
                peak.peak_to_mean.min(30.0),
            );
        }
        // The low-accuracy Earth surface prior regularizes weak vertical geometry.
        let radius = norm(position);
        let height = crate::ecef_to_geodetic(position).height_m;
        let [x, y, z] = position.map(|axis| axis / radius);
        equations.add([x, y, z, 0.0], -height / SCALE, 120.0);
        let update = equations.solve()?;
        for axis in 0..3 {
            position[axis] += update[axis].clamp(-10.0, 10.0) * SCALE;
        }
        clock_rate += update[3];
        if norm([update[0], update[1], update[2]]) < 1e-5 {
            break;
        }
    }
    (norm(position) > 6_000_000.0 && norm(position) < 6_800_000.0).then_some(position)
}

fn refine_doppler(samples: &[Sample], rate: f64, peak: AcquisitionPeak, periods: usize) -> f64 {
    if periods < 2 {
        return peak.doppler_hz;
    }
    let code = ca_code(peak.prn).unwrap();
    let blocks = periods * 2;
    let mut prompts = vec![[0.0, 0.0]; blocks];
    for (index, &[i, q]) in samples.iter().enumerate() {
        let seconds = index as f64 / rate;
        let period = (seconds * 2000.0) as usize;
        if period >= blocks {
            break;
        }
        let phase =
            (seconds * 1_023_000.0 - peak.code_delay_chips).rem_euclid(CA_CODE_LENGTH as f64);
        let chip = f64::from(code[phase as usize % CA_CODE_LENGTH]);
        let (sin, cos) = (-TAU * peak.doppler_hz * seconds).sin_cos();
        let (i, q) = (f64::from(i), f64::from(q));
        prompts[period][0] += chip * (i * cos - q * sin);
        prompts[period][1] += chip * (q * cos + i * sin);
    }
    let mut residual: f64 = 0.0;
    for lag in [1, 2, 4, 8].into_iter().filter(|&lag| blocks >= 2 * lag) {
        let mut difference = [0.0, 0.0];
        for (&[a, b], &[c, d]) in prompts.iter().zip(&prompts[lag..]) {
            let dot = a * c + b * d;
            let cross = a * d - b * c;
            difference[0] += dot * dot - cross * cross;
            difference[1] += 2.0 * dot * cross;
        }
        let interval = lag as f64 * 0.0005;
        let period = 0.5 / interval;
        let measured = difference[1].atan2(difference[0]) / (2.0 * TAU * interval);
        residual = measured + ((residual - measured) / period).round() * period;
    }
    if residual.abs() < 490.0 {
        peak.doppler_hz + residual
    } else {
        peak.doppler_hz
    }
}
