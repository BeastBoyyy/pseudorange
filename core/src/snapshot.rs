//! Coarse-time GPS positioning from fractional code phases and RINEX aid.

use crate::position::{NormalEquations, dot, norm};
use crate::{
    AcquisitionConfig, AcquisitionError, AcquisitionPeak, CA_CODE_LENGTH, Fix, GPS_L1_HZ,
    GPS_WEEK_SECONDS, Observation, RinexNav, SPEED_OF_LIGHT, Sample, SatelliteState, acquire,
    earth_rotation, solve_position,
};
use std::collections::HashSet;
use std::fmt;

#[derive(Debug, Clone)]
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
    let peaks = cold_peaks(
        samples,
        rate,
        navigation,
        week,
        approximate_tow,
        search,
        false,
    )?;
    solve_cold(peaks, navigation, week, approximate_tow, true)
}

pub(crate) fn cold_peaks(
    samples: &[Sample],
    rate: f64,
    navigation: &RinexNav,
    week: i32,
    approximate_tow: f64,
    search: AcquisitionConfig,
    use_correlator: bool,
) -> Result<Vec<AcquisitionPeak>, SnapshotError> {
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
    let span = (0.75 * f64::from(search.doppler_step_hz)).clamp(200.0, 450.0);
    peaks = peaks
        .into_iter()
        .filter_map(|peak| {
            let refined = crate::burst::refine(&samples[..required], rate, peak, span)?;
            if use_correlator {
                Some(refined)
            } else {
                Some(AcquisitionPeak {
                    doppler_hz: refined.doppler_hz,
                    ..peak
                })
            }
        })
        .collect();
    Ok(peaks)
}

// A cross-correlation peak can pass the noise threshold and spoil the Doppler
// initializer. Require six remaining signals for an exclusion attempt.
pub(crate) fn solve_cold(
    peaks: Vec<AcquisitionPeak>,
    nav: &RinexNav,
    week: i32,
    tow: f64,
    tropo: bool,
) -> Result<SnapshotFix, SnapshotError> {
    let first = solve_peaks(peaks.clone(), nav, week, tow, tropo, None, false);
    if first.is_ok() || peaks.len() < 7 {
        return first;
    }
    let mut best = None;
    for skip in 0..peaks.len() {
        let mut subset = peaks.clone();
        subset.remove(skip);
        if let Ok(mut sol) = solve_peaks(subset, nav, week, tow, tropo, None, false) {
            let cost = sol.fix.residuals_m.iter().map(|(_, v)| v * v).sum::<f64>();
            if best.as_ref().is_none_or(|(v, _)| cost < *v) {
                sol.fix.excluded_prn = Some(peaks[skip].prn);
                best = Some((cost, sol));
            }
        }
    }
    best.map_or(first, |(_, sol)| Ok(sol))
}

pub(crate) fn solve_peaks(
    peaks: Vec<AcquisitionPeak>,
    navigation: &RinexNav,
    week: i32,
    approximate_tow: f64,
    tropo: bool,
    prior: Option<[f64; 3]>,
    fixed_time: bool,
) -> Result<SnapshotFix, SnapshotError> {
    if peaks.len() < 5 {
        return Err(SnapshotError::InsufficientSatellites);
    }
    let ephemerides: Vec<_> = peaks
        .iter()
        .map(|p| navigation.ephemeris(p.prn, week, approximate_tow).copied())
        .collect::<Option<_>>()
        .ok_or(SnapshotError::InsufficientSatellites)?;
    let states: Vec<_> = ephemerides
        .iter()
        .map(|eph| eph.state_at(approximate_tow - 0.075))
        .collect();
    let coarse = prior
        .or_else(|| doppler_position(&peaks, &states))
        .ok_or(SnapshotError::NoCoarsePosition)?;
    let fractions: Vec<_> = peaks
        .iter()
        .map(|p| -p.code_delay_chips / CA_CODE_LENGTH as f64)
        .collect();
    let mut best = None;
    let mut unique = HashSet::new();
    let radius = if prior.is_some() { 0 } else { 2 };
    for x in -radius..=radius {
        for y in -radius..=radius {
            for z in -radius..=radius {
                let seed: [f64; 3] = std::array::from_fn(|axis| {
                    coarse[axis] + 90_000.0 * f64::from([x, y, z][axis])
                });
                // A common fractional clock error must not split the integer
                // rounding decisions. Form all differences against one PRN.
                let predicted: Vec<_> = states
                    .iter()
                    .zip(&fractions)
                    .map(|(state, fraction)| {
                        let range =
                            norm(std::array::from_fn(|axis| state.ecef_m[axis] - seed[axis]));
                        1000.0 * (approximate_tow - range / SPEED_OF_LIGHT + state.clock_bias_s)
                            - fraction
                    })
                    .collect();
                let integers: Vec<_> = predicted
                    .iter()
                    .map(|p| (p - predicted[0]).round() as i64)
                    .collect();
                if !unique.insert(integers.clone()) {
                    continue;
                }
                let observations: Vec<_> = ephemerides
                    .iter()
                    .zip(&peaks)
                    .zip(fractions.iter().zip(&integers))
                    .map(|((&ephemeris, peak), (&phase, &integer))| Observation {
                        ephemeris,
                        sv_tow_seconds: (predicted[0].round() + integer as f64 + phase) / 1000.0,
                        doppler_hz: None,
                        cn0_db_hz: 30.0 + 10.0 * peak.peak_to_mean.log10(),
                    })
                    .collect();
                let solve = |offset: f64| {
                    let shifted: Vec<_> = observations
                        .iter()
                        .map(|obs| Observation {
                            sv_tow_seconds: obs.sv_tow_seconds + offset,
                            ..*obs
                        })
                        .collect();
                    let fix = solve_position(&shifted, navigation.ionosphere, tropo).ok()?;
                    let cost = fix.residuals_m.iter().map(|(_, v)| v * v).sum::<f64>();
                    Some((cost, fix))
                };
                let Some((cost, fix)) = solve(0.0) else {
                    continue;
                };
                if cost > peaks.len() as f64 * 5000.0_f64.powi(2)
                    || !(-10_000.0..=30_000.0).contains(&fix.geodetic.height_m)
                {
                    continue;
                }
                // Profile out xyz and receiver bias. Locally the remaining
                // squared range error is quadratic in the common time shift.
                let mut offset = 0.0;
                let mut solution = (cost, fix);
                for h in [0.25, 0.025] {
                    if fixed_time {
                        break;
                    }
                    let (Some((left, _)), Some((right, _))) =
                        (solve(offset - h), solve(offset + h))
                    else {
                        break;
                    };
                    let curvature = left + right - 2.0 * solution.0;
                    if curvature <= 1e-6 {
                        break;
                    }
                    let candidate =
                        (offset + 0.5 * h * (left - right) / curvature).clamp(-2.0, 2.0);
                    if let Some(trial) = solve(candidate)
                        && trial.0 < solution.0
                    {
                        offset = candidate;
                        solution = trial;
                    } else {
                        break;
                    }
                }
                let (score, fix) = solution;
                if (-1000.0..=20_000.0).contains(&fix.geodetic.height_m)
                    && norm(std::array::from_fn(|i| fix.ecef_m[i] - coarse[i])) < 420_000.0
                    && score <= 45.0_f64.powi(2) * (peaks.len() - 4) as f64
                    && best.as_ref().is_none_or(|(old, _)| score < *old)
                {
                    best = Some((score, fix));
                }
            }
        }
    }
    let (_, fix) = best.ok_or(SnapshotError::NoConsistentFix)?;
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
