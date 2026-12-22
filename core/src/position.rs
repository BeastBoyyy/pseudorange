//! Weighted least squares on GPS broadcast states and code transmit times.

use crate::{
    BroadcastEphemeris, EARTH_ROTATION_RATE, GPS_L1_HZ, GPS_WEEK_SECONDS, Ionosphere,
    SPEED_OF_LIGHT, wrap_week,
};
use std::f64::consts::{PI, TAU};
use std::fmt;

const WGS84_A: f64 = 6_378_137.0;
const WGS84_E2: f64 = 0.006_694_379_990_14;

#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub ephemeris: BroadcastEphemeris,
    /// Satellite-clock transmit time at the common receiver sample.
    pub sv_tow_seconds: f64,
    pub doppler_hz: Option<f64>,
    pub cn0_db_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geodetic {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub height_m: f64,
}

#[derive(Debug, Clone)]
pub struct Fix {
    pub ecef_m: [f64; 3],
    pub geodetic: Geodetic,
    pub gps_tow_seconds: f64,
    pub receiver_time_reference_seconds: f64,
    pub clock_bias_m: f64,
    pub velocity_mps: Option<[f64; 3]>,
    pub clock_drift_mps: Option<f64>,
    pub iterations: Vec<[f64; 3]>,
    pub residuals_m: Vec<(u8, f64)>,
    pub excluded_prn: Option<u8>,
    pub sky_positions: Vec<(u8, f64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionError {
    InsufficientSatellites,
    InvalidObservation,
    PoorGeometry,
    NoConvergence,
    InconsistentMeasurements,
}

impl fmt::Display for PositionError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientSatellites => write!(out, "at least four observations are required"),
            Self::InvalidObservation => write!(out, "invalid or repeated satellite observation"),
            Self::PoorGeometry => write!(out, "satellite geometry is singular"),
            Self::InconsistentMeasurements => {
                write!(out, "position observations failed residual consistency")
            }
            Self::NoConvergence => write!(out, "position iteration did not converge"),
        }
    }
}

impl std::error::Error for PositionError {}

struct Range {
    prn: u8,
    sat_ecef: [f64; 3],
    sat_velocity: [f64; 3],
    corrected_range_m: f64,
    corrected_rate_mps: Option<f64>,
    weight: f64,
}

pub fn solve_position(
    observations: &[Observation],
    ionosphere: Option<Ionosphere>,
    apply_troposphere: bool,
) -> Result<Fix, PositionError> {
    if observations.len() < 4 {
        return Err(PositionError::InsufficientSatellites);
    }
    let tow_origin = observations[0].sv_tow_seconds;
    let time_reference = tow_origin + 0.075;
    let mut ranges = Vec::with_capacity(observations.len());
    let mut prns = [false; 33];
    for obs in observations {
        let eph = obs.ephemeris;
        if !(1..=32).contains(&eph.prn)
            || std::mem::replace(&mut prns[usize::from(eph.prn)], true)
            || !obs.sv_tow_seconds.is_finite()
            || !obs.cn0_db_hz.is_finite()
            || obs.doppler_hz.is_some_and(|doppler| !doppler.is_finite())
        {
            return Err(PositionError::InvalidObservation);
        }
        let clock = eph.state_at(obs.sv_tow_seconds).clock_bias_s;
        let state = eph.state_at(obs.sv_tow_seconds - clock);
        if !state.clock_bias_s.is_finite() || state.ecef_m.iter().any(|coord| !coord.is_finite()) {
            return Err(PositionError::InvalidObservation);
        }
        let range =
            SPEED_OF_LIGHT * (wrap_week(time_reference - obs.sv_tow_seconds) + state.clock_bias_s);
        ranges.push(Range {
            prn: eph.prn,
            sat_ecef: state.ecef_m,
            sat_velocity: state.velocity_mps,
            corrected_range_m: range,
            corrected_rate_mps: obs.doppler_hz.map(|doppler| {
                -SPEED_OF_LIGHT * doppler / GPS_L1_HZ + SPEED_OF_LIGHT * state.clock_drift_sps
            }),
            weight: 10_f64.powf((obs.cn0_db_hz.clamp(30.0, 48.0) - 40.0) / 10.0),
        });
    }

    let mut position = [0.0; 3];
    let mut bias = 0.0;
    let mut iterations = Vec::new();
    for _ in 0..15 {
        let mut system = NormalEquations::default();
        let geographic = (norm(position) > 5_000_000.0).then(|| ecef_to_geodetic(position));
        for range in &ranges {
            let (distance, line_of_sight) = geometry(range, position);
            let delay = geographic.map_or(0.0, |geographic| {
                atmospheric_delay(
                    geographic,
                    line_of_sight,
                    time_reference,
                    ionosphere,
                    apply_troposphere,
                )
            });
            system.add(
                row(line_of_sight),
                range.corrected_range_m - distance - bias - delay,
                range.weight,
            );
        }
        let update = system.solve().ok_or(PositionError::PoorGeometry)?;
        for axis in 0..3 {
            position[axis] += update[axis];
        }
        bias += update[3];
        iterations.push(position);
        if norm([update[0], update[1], update[2]]) < 0.001 && update[3].abs() < 0.001 {
            let tow = (time_reference - bias / SPEED_OF_LIGHT).rem_euclid(GPS_WEEK_SECONDS);
            let geographic = ecef_to_geodetic(position);
            let mut velocity = NormalEquations::default();
            let mut velocity_count = 0;
            let mut residuals_m = Vec::with_capacity(ranges.len());
            let mut sky_positions = Vec::with_capacity(ranges.len());
            for range in &ranges {
                let (distance, line_of_sight) = geometry(range, position);
                let delay = atmospheric_delay(
                    geographic,
                    line_of_sight,
                    tow,
                    ionosphere,
                    apply_troposphere,
                );
                let (azimuth, elevation) = look_angles(geographic, line_of_sight);
                sky_positions.push((range.prn, azimuth.to_degrees(), elevation.to_degrees()));
                residuals_m.push((range.prn, range.corrected_range_m - distance - bias - delay));
                if let Some(range_rate) = range.corrected_rate_mps {
                    let sat_velocity =
                        earth_rotation(range.sat_velocity, distance / SPEED_OF_LIGHT);
                    velocity.add(
                        row(line_of_sight),
                        range_rate - dot(sat_velocity, line_of_sight),
                        range.weight,
                    );
                    velocity_count += 1;
                }
            }
            let speed = (velocity_count >= 4).then(|| velocity.solve()).flatten();
            return Ok(Fix {
                ecef_m: position,
                geodetic: geographic,
                gps_tow_seconds: tow,
                receiver_time_reference_seconds: time_reference.rem_euclid(GPS_WEEK_SECONDS),
                clock_bias_m: bias,
                velocity_mps: speed.map(|speed| [speed[0], speed[1], speed[2]]),
                clock_drift_mps: speed.map(|speed| speed[3]),
                iterations,
                residuals_m,
                sky_positions,
                excluded_prn: None,
            });
        }
    }
    Err(PositionError::NoConvergence)
}

pub fn earth_rotation(ecef_at_transmission: [f64; 3], flight_seconds: f64) -> [f64; 3] {
    let [x, y, z] = ecef_at_transmission;
    let (sin, cos) = (EARTH_ROTATION_RATE * flight_seconds).sin_cos();
    [cos * x + sin * y, -sin * x + cos * y, z]
}

pub fn ecef_to_geodetic([x, y, z]: [f64; 3]) -> Geodetic {
    let p = x.hypot(y);
    let lon = y.atan2(x);
    if p < 1e-8 {
        return Geodetic {
            latitude_deg: if z < 0.0 { -90.0 } else { 90.0 },
            longitude_deg: 0.0,
            height_m: z.abs() - WGS84_A * (1.0 - WGS84_E2).sqrt(),
        };
    }
    let mut lat = z.atan2(p * (1.0 - WGS84_E2));
    for _ in 0..8 {
        let sin_lat = lat.sin();
        let normal_radius = WGS84_A / (1.0 - WGS84_E2 * sin_lat * sin_lat).sqrt();
        lat = (z + WGS84_E2 * normal_radius * sin_lat).atan2(p);
    }
    let (sin_lat, cos_lat) = lat.sin_cos();
    let height = p * cos_lat + z * sin_lat - WGS84_A * (1.0 - WGS84_E2 * sin_lat * sin_lat).sqrt();
    Geodetic {
        latitude_deg: lat.to_degrees(),
        longitude_deg: lon.to_degrees(),
        height_m: height,
    }
}

fn geometry(range: &Range, receiver: [f64; 3]) -> (f64, [f64; 3]) {
    let initial_range = norm(std::array::from_fn(|axis| {
        range.sat_ecef[axis] - receiver[axis]
    }));
    let rotated = earth_rotation(range.sat_ecef, initial_range / SPEED_OF_LIGHT);
    let delta = std::array::from_fn(|axis| rotated[axis] - receiver[axis]);
    let distance = norm(delta);
    (distance, delta.map(|axis| axis / distance))
}

pub fn atmospheric_delay(
    receiver: Geodetic,
    los: [f64; 3],
    tow: f64,
    ionosphere: Option<Ionosphere>,
    tropo: bool,
) -> f64 {
    let lat = receiver.latitude_deg.to_radians();
    let (azimuth, elevation) = look_angles(receiver, los);
    let elevation = elevation.max(5_f64.to_radians());
    let mut correction = ionosphere.map_or(0.0, |model| {
        let elevation_sc = elevation / PI;
        let psi = 0.0137 / (elevation_sc + 0.11) - 0.022;

        let latitude = (lat / PI + psi * azimuth.cos()).clamp(-0.416, 0.416);
        let longitude =
            receiver.longitude_deg / 180.0 + psi * azimuth.sin() / (PI * latitude).cos();
        let geomagnetic_lat = latitude + 0.064 * (PI * (longitude - 1.617)).cos();
        let local_time = (43_200.0 * longitude + tow).rem_euclid(86_400.0);
        let amplitude = polynomial(model.alpha, geomagnetic_lat).max(0.0);
        let period = polynomial(model.beta, geomagnetic_lat).max(72_000.0);
        let phase = TAU * (local_time - 50_400.0) / period;
        let amplitude_term = if phase.abs() < 1.57 {
            amplitude * (1.0 - phase * phase / 2.0 + phase.powi(4) / 24.0)
        } else {
            0.0
        };
        SPEED_OF_LIGHT * (1.0 + 16.0 * (0.53 - elevation_sc).powi(3)) * (5e-9 + amplitude_term)
    });
    if tropo {
        let height = receiver.height_m.clamp(0.0, 10_000.0);
        let temp_k = 288.15 - 0.0065 * height;
        let pressure_hpa = 1013.25 * (1.0 - 2.2557e-5 * height).powf(5.2568);
        let vapor_hpa = 0.5 * 6.108 * (17.15 * (temp_k - 273.15) / (temp_k - 38.45)).exp();
        let denominator = 1.0 - 0.00266 * (2.0 * lat).cos() - 0.00028 * height / 1000.0;
        let zenith = 0.0022768 * pressure_hpa / denominator
            + 0.002277 * (1255.0 / temp_k + 0.05) * vapor_hpa;
        correction += zenith / elevation.sin();
    }
    correction
}

fn polynomial([a, b, c, d]: [f64; 4], x: f64) -> f64 {
    a + x * (b + x * (c + x * d))
}

fn row(los: [f64; 3]) -> [f64; 4] {
    [-los[0], -los[1], -los[2], 1.0]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn norm(coordinates: [f64; 3]) -> f64 {
    dot(coordinates, coordinates).sqrt()
}

#[derive(Default)]
pub(crate) struct NormalEquations {
    augmented: [[f64; 5]; 4],
}

impl NormalEquations {
    pub(crate) fn add(&mut self, design: [f64; 4], residual: f64, weight: f64) {
        for (i, output) in self.augmented.iter_mut().enumerate() {
            let factor = design[i] * weight;
            for (value, coefficient) in output[..4].iter_mut().zip(design) {
                *value += factor * coefficient;
            }
            output[4] += factor * residual;
        }
    }

    pub(crate) fn solve(mut self) -> Option<[f64; 4]> {
        for i in 0..4 {
            let pivot = (i..4).max_by(|&left, &right| {
                self.augmented[left][i]
                    .abs()
                    .total_cmp(&self.augmented[right][i].abs())
            })?;
            if !self.augmented[pivot][i].is_finite() || self.augmented[pivot][i].abs() < 1e-10 {
                return None;
            }
            self.augmented.swap(i, pivot);
            let scale = self.augmented[i][i];
            for value in &mut self.augmented[i][i..] {
                *value /= scale;
            }
            let leading = self.augmented[i];
            for (j, output) in self.augmented.iter_mut().enumerate() {
                if j != i {
                    let factor = output[i];
                    for (value, coefficient) in output[i..].iter_mut().zip(&leading[i..]) {
                        *value -= factor * coefficient;
                    }
                }
            }
        }
        let solved = self.augmented.map(|row| row[4]);
        solved
            .iter()
            .all(|value| value.is_finite())
            .then_some(solved)
    }
}

fn look_angles(receiver: Geodetic, los: [f64; 3]) -> (f64, f64) {
    let (sin_lat, cos_lat) = receiver.latitude_deg.to_radians().sin_cos();
    let (sin_lon, cos_lon) = receiver.longitude_deg.to_radians().sin_cos();
    let east = dot(los, [-sin_lon, cos_lon, 0.0]);
    let north = dot(los, [-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat]);
    let up = dot(los, [cos_lat * cos_lon, cos_lat * sin_lon, sin_lat]);
    (
        east.atan2(north).rem_euclid(TAU),
        up.clamp(-1.0, 1.0).asin(),
    )
}
