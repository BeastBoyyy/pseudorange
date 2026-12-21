//! Parallel code-phase search with noncoherent accumulation of 1 ms powers.

use crate::fft::{Fft, multiply};
use crate::{CA_CODE_LENGTH, Sample, ca_code};
use std::f64::consts::TAU;
use std::fmt;

const DELAY_BINS: usize = 4096;
const CHIPS_PER_BIN: f64 = CA_CODE_LENGTH as f64 / DELAY_BINS as f64;

#[derive(Clone, Copy, Debug)]
pub struct AcquisitionConfig {
    pub periods: usize,
    pub max_doppler_hz: u32,
    pub doppler_step_hz: u32,
    /// Nominal family-wise probability under independent complex Gaussian noise.
    pub false_alarm_probability: f64,
}

impl Default for AcquisitionConfig {
    fn default() -> Self {
        Self {
            periods: 10,
            max_doppler_hz: 10_000,
            doppler_step_hz: 500,
            false_alarm_probability: 0.01,
        }
    }
}

impl AcquisitionConfig {
    pub fn required_samples(self, sample_rate_hz: f64) -> Result<usize, AcquisitionError> {
        if !(1_800_000.0..=50_000_000.0).contains(&sample_rate_hz) {
            return Err(AcquisitionError::InvalidRate);
        }
        if !(1..=20).contains(&self.periods)
            || self.doppler_step_hz == 0
            || self.max_doppler_hz > 100_000
            || self.max_doppler_hz / self.doppler_step_hz > 128
            || !self.false_alarm_probability.is_finite()
            || self.false_alarm_probability <= 0.0
            || self.false_alarm_probability >= 1.0
        {
            return Err(AcquisitionError::InvalidSearch);
        }
        Ok((self.periods as f64 * sample_rate_hz / 1000.0).ceil() as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AcquisitionPeak {
    pub prn: u8,
    /// Positive delay of the received code relative to capture sample zero.
    pub code_delay_chips: f64,
    pub doppler_hz: f64,
    pub peak_to_mean: f64,
}

pub struct AcquisitionSurface {
    pub prn: u8,
    pub delay_bins: usize,
    pub doppler_hz: Vec<i32>,
    /// Doppler rows of circular code delay bins, normalized by each row mean.
    pub normalized_power: Vec<f32>,
}

pub struct AcquisitionResult {
    pub detections: Vec<AcquisitionPeak>,
    pub threshold: f64,
    pub surface: Option<AcquisitionSurface>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquisitionError {
    InvalidRate,
    InvalidSearch,
    InvalidPrns,
    ShortCapture { required: usize },
    NonFiniteSample,
}

impl fmt::Display for AcquisitionError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRate => write!(
                out,
                "acquisition sample rate must be between 1.8 and 50 MHz"
            ),
            Self::InvalidSearch => write!(out, "invalid acquisition search parameters"),
            Self::InvalidPrns => write!(
                out,
                "select distinct PRNs from 1 to 32 and include the surface PRN"
            ),
            Self::ShortCapture { required } => {
                write!(out, "acquisition requires {required} samples")
            }
            Self::NonFiniteSample => write!(out, "acquisition input contains a non-finite sample"),
        }
    }
}

impl std::error::Error for AcquisitionError {}

struct Channel {
    code_spectrum: Vec<Sample>,
    power: Vec<f32>,
    best: AcquisitionPeak,
}

/// Search the first configured milliseconds for the given PRNs. Request at
/// most one full correlation surface to keep memory independent of PRN count.
pub fn acquire(
    samples: &[Sample],
    sample_rate_hz: f64,
    prns: &[u8],
    config: AcquisitionConfig,
    surface_prn: Option<u8>,
) -> Result<AcquisitionResult, AcquisitionError> {
    let required = config.required_samples(sample_rate_hz)?;
    let samples = samples
        .get(..required)
        .ok_or(AcquisitionError::ShortCapture { required })?;
    let mut seen = [false; 33];
    if prns.is_empty() || surface_prn.is_some_and(|prn| !prns.contains(&prn)) {
        return Err(AcquisitionError::InvalidPrns);
    }
    let fft = Fft::new(DELAY_BINS);
    let mut channels = Vec::new();
    for &prn in prns {
        let chips = ca_code(prn).ok_or(AcquisitionError::InvalidPrns)?;
        if std::mem::replace(&mut seen[usize::from(prn)], true) {
            return Err(AcquisitionError::InvalidPrns);
        }
        let mut code_spectrum: Vec<_> = (0..DELAY_BINS)
            .map(|n| [f32::from(chips[n * CA_CODE_LENGTH / DELAY_BINS]), 0.0])
            .collect();
        fft.transform(&mut code_spectrum, false);
        for [_, imag] in &mut code_spectrum {
            *imag = -*imag;
        }
        channels.push(Channel {
            code_spectrum,
            power: vec![0.0; DELAY_BINS],
            best: AcquisitionPeak {
                prn,
                code_delay_chips: 0.0,
                doppler_hz: 0.0,
                peak_to_mean: 0.0,
            },
        });
    }

    let half = (config.max_doppler_hz / config.doppler_step_hz) as i32;
    let frequencies: Vec<i32> = (-half..=half)
        .map(|index| (i64::from(index) * i64::from(config.doppler_step_hz)) as i32)
        .collect();
    let trials = frequencies.len() * channels.len() * DELAY_BINS;
    let threshold = noise_threshold(
        config.periods,
        config.false_alarm_probability / trials as f64,
    );
    let mut surface = surface_prn.map(|prn| AcquisitionSurface {
        prn,
        delay_bins: DELAY_BINS,
        doppler_hz: frequencies.clone(),
        normalized_power: Vec::with_capacity(frequencies.len() * DELAY_BINS),
    });
    let grid = acquisition_grid(samples, sample_rate_hz, config.periods)?;
    let mut wiped = vec![[0.0; 2]; DELAY_BINS];
    let mut correlation = wiped.clone();
    let mut carrier = wiped.clone();

    for frequency in frequencies {
        let radians = -TAU * f64::from(frequency) / (DELAY_BINS as f64 * 1000.0);
        for (index, phasor) in carrier.iter_mut().enumerate() {
            let (sin, cos) = (radians * index as f64).sin_cos();
            *phasor = [cos as f32, sin as f32];
        }
        for channel in &mut channels {
            channel.power.fill(0.0);
        }
        for period in grid.as_chunks::<DELAY_BINS>().0 {
            for ((out, &sample), &phasor) in wiped.iter_mut().zip(period).zip(&carrier) {
                *out = multiply(sample, phasor);
            }
            fft.transform(&mut wiped, false);

            for channel in &mut channels {
                for ((bin, &sample), &code) in correlation
                    .iter_mut()
                    .zip(&wiped)
                    .zip(&channel.code_spectrum)
                {
                    *bin = multiply(sample, code);
                }
                fft.transform(&mut correlation, true);
                for (power, &[i, q]) in channel.power.iter_mut().zip(&correlation) {
                    *power += i * i + q * q;
                }
            }
        }
        for channel in &mut channels {
            score_row(channel, frequency, &mut surface);
        }
    }

    let mut detections: Vec<_> = channels
        .into_iter()
        .map(|ch| ch.best)
        .filter(|peak| peak.peak_to_mean >= threshold)
        .collect();
    detections.sort_by(|a, b| b.peak_to_mean.total_cmp(&a.peak_to_mean));
    Ok(AcquisitionResult {
        detections,
        threshold,
        surface,
    })
}

fn acquisition_grid(
    samples: &[Sample],
    rate: f64,
    periods: usize,
) -> Result<Vec<Sample>, AcquisitionError> {
    let mut maximum = 0.0_f32;
    for value in samples.iter().flatten() {
        if !value.is_finite() {
            return Err(AcquisitionError::NonFiniteSample);
        }
        maximum = maximum.max(value.abs());
    }
    let scale = if maximum > 0.0 {
        f64::from(maximum).recip()
    } else {
        1.0
    };
    let stride = rate / (DELAY_BINS as f64 * 1000.0);
    let grid = (0..periods * DELAY_BINS)
        .map(|index| {
            let index = index as f64 * stride;
            let left = index as usize;
            let weight_right = scale * (index - left as f64);
            let weight_left = scale - weight_right;
            let a = samples[left];
            let b = samples.get(left + 1).copied().unwrap_or(a);
            [
                (f64::from(a[0]) * weight_left + f64::from(b[0]) * weight_right) as f32,
                (f64::from(a[1]) * weight_left + f64::from(b[1]) * weight_right) as f32,
            ]
        })
        .collect();
    Ok(grid)
}

fn score_row(channel: &mut Channel, frequency: i32, surface: &mut Option<AcquisitionSurface>) {
    let mut high = 0.0;
    let mut bin = 0;
    let mut sum = 0.0_f64;
    for (index, &value) in channel.power.iter().enumerate() {
        if value > high {
            high = value;
            bin = index;
        }
        sum += f64::from(value);
    }
    let scale = if sum > 0.0 {
        DELAY_BINS as f64 / sum
    } else {
        0.0
    };
    let score = f64::from(high) * scale;
    if score > channel.best.peak_to_mean {
        let left = f64::from(channel.power[(bin + DELAY_BINS - 1) % DELAY_BINS]);
        let right = f64::from(channel.power[(bin + 1) % DELAY_BINS]);
        let curvature = 2.0 * (left - 2.0 * f64::from(high) + right);
        let offset = if curvature < 0.0 {
            (left - right) / curvature
        } else {
            0.0
        };
        channel.best.code_delay_chips =
            (bin as f64 + offset).rem_euclid(DELAY_BINS as f64) * CHIPS_PER_BIN;
        channel.best.doppler_hz = f64::from(frequency);
        channel.best.peak_to_mean = score;
    }
    if let Some(surface) = surface
        .as_mut()
        .filter(|surface| surface.prn == channel.best.prn)
    {
        surface.normalized_power.extend(
            channel
                .power
                .iter()
                .map(|&value| (f64::from(value) * scale) as f32),
        );
    }
}

fn noise_threshold(periods: usize, cell_false_alarm: f64) -> f64 {
    // The normalized sum of independent exponential powers is gamma-shaped.
    let mut low = 1.0;
    let mut high = 2048.0;
    for _ in 0..32 {
        let middle = (low + high) * 0.5;
        let x = middle * periods as f64;
        let mut term = 1.0_f64;
        let mut sum = term;
        for k in 1..periods {
            term *= x / k as f64;
            sum += term;
        }
        if sum * (-x).exp() > cell_false_alarm {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}
