//! Defensive navigation consistency checks on observations and feature logs.

use crate::{Fix, Ionosphere, Observation, PositionError, solve_position};

/// Apply a residual consistency test followed by single-satellite exclusion.
/// With only four observations there is no redundancy for a residual test.
pub fn checked_position(
    observations: &[Observation],
    ionosphere: Option<Ionosphere>,
    tropo: bool,
) -> Result<Fix, PositionError> {
    let initial = solve_position(observations, ionosphere, tropo)?;
    if observations.len() < 5 || consistency(&initial) <= 30.0 {
        return Ok(initial);
    }
    if observations.len() < 6 {
        return Err(PositionError::InconsistentMeasurements);
    }

    let mut subset = Vec::with_capacity(observations.len() - 1);
    let mut best: Option<(f64, Fix)> = None;
    for index in 0..observations.len() {
        subset.clear();
        subset.extend_from_slice(&observations[..index]);
        subset.extend_from_slice(&observations[index + 1..]);
        if let Ok(mut fix) = solve_position(&subset, ionosphere, tropo) {
            let metric = consistency(&fix);
            if metric <= 30.0 && best.as_ref().is_none_or(|(score, _)| metric < *score) {
                fix.excluded_prn = Some(observations[index].ephemeris.prn);
                best = Some((metric, fix));
            }
        }
    }
    best.map(|(_, fix)| fix)
        .ok_or(PositionError::InconsistentMeasurements)
}

fn consistency(fix: &Fix) -> f64 {
    let sum = fix
        .residuals_m
        .iter()
        .map(|(_, value)| value.powi(2))
        .sum::<f64>();
    (sum / fix.residuals_m.len().saturating_sub(4).max(1) as f64).sqrt()
}

pub struct IntegrityEpoch<'a> {
    pub time_seconds: f64,
    /// Clock bias against a continuous receiver sample clock, in metres.
    pub clock_bias_m: f64,
    pub clock_drift_mps: f64,
    pub cn0_db_hz: &'a [f64],
    pub range_residuals_m: &'a [f64],
    pub doppler_residuals_hz: &'a [f64],
    /// Peak-to-primary ratios of separately resolved secondary peaks.
    pub secondary_peak_ratios: &'a [f64],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IntegrityScores {
    pub clock: f64,
    pub uniform_strength: f64,
    pub range: f64,
    pub doppler: f64,
    pub peak_shape: f64,
}

impl IntegrityScores {
    pub fn maximum(self) -> f64 {
        self.clock
            .max(self.uniform_strength)
            .max(self.range)
            .max(self.doppler)
            .max(self.peak_shape)
    }
}

#[derive(Default)]
pub struct IntegrityMonitor {
    previous: Option<(f64, f64, f64)>,
    strength_baseline: Option<f64>,
}

impl IntegrityMonitor {
    /// Compute dimensionless scores. A unit score is the engineering operating
    /// point used by the repeatable benchmark. Gaps reset the clock comparison.
    pub fn update(&mut self, epoch: IntegrityEpoch<'_>) -> IntegrityScores {
        let clock = self.previous.map_or(0.0, |(time, bias, drift)| {
            let dt = epoch.time_seconds - time;
            if !(0.0..=5.0).contains(&dt) || dt == 0.0 {
                return 0.0;
            }
            let advance = dt * (epoch.clock_drift_mps + drift) * 0.5;
            let change = (epoch.clock_bias_m - bias - advance).abs();
            let drift_change = (epoch.clock_drift_mps - drift).abs();
            (change / 30.0).max(drift_change / 12.0)
        });
        self.previous = Some((
            epoch.time_seconds,
            epoch.clock_bias_m,
            epoch.clock_drift_mps,
        ));

        let mut uniform_strength = 0.0;
        if epoch.cn0_db_hz.len() >= 4 {
            let average = epoch.cn0_db_hz.iter().sum::<f64>() / epoch.cn0_db_hz.len() as f64;
            let spread = (epoch
                .cn0_db_hz
                .iter()
                .map(|value| (value - average).powi(2))
                .sum::<f64>()
                / epoch.cn0_db_hz.len() as f64)
                .sqrt();
            let baseline = self.strength_baseline.unwrap_or(average);
            uniform_strength = ((average - baseline).max(0.0) / 1.5) * (1.25 / spread.max(0.25));
            self.strength_baseline = Some(baseline + (average - baseline) * 0.02);
        }
        IntegrityScores {
            clock,
            uniform_strength,
            range: rms(epoch.range_residuals_m) / 12.0,
            doppler: rms(epoch.doppler_residuals_hz) / 12.0,
            peak_shape: epoch
                .secondary_peak_ratios
                .iter()
                .copied()
                .fold(0.0, f64::max)
                / 0.72,
        }
    }
}

fn rms(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    (values.iter().map(|value| value.powi(2)).sum::<f64>() / values.len() as f64).sqrt()
}
