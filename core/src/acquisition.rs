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
    peak_to_sidelobe: f64,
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
            peak_to_sidelobe: 0.0,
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
    let threshold = detection_threshold(config, channels.len());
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

    let detections = filter_peaks(
        channels
            .into_iter()
            .map(|channel| (channel.best, channel.peak_to_sidelobe)),
        threshold,
    );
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
    if stride > 1.1 {
        return Ok(decimate_grid(samples, scale, stride, periods * DELAY_BINS));
    }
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
        // Cross-correlations between PRNs can clear the noise-only threshold.
        // Compare with the strongest separated peak outside the main lobe.
        let sidelobe = channel
            .power
            .iter()
            .enumerate()
            .filter(|&(index, _)| {
                let distance = index.abs_diff(bin);
                distance.min(DELAY_BINS - distance) > 6
            })
            .map(|(_, &value)| value)
            .fold(0.0, f32::max);
        channel.peak_to_sidelobe = f64::from(high / sidelobe.max(f32::MIN_POSITIVE));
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

/// Nominal cell threshold for a validated acquisition configuration.
pub fn detection_threshold(config: AcquisitionConfig, prns: usize) -> f64 {
    let frequencies = 2 * (config.max_doppler_hz / config.doppler_step_hz) as usize + 1;
    let cells = frequencies * prns * DELAY_BINS;
    noise_threshold(
        config.periods,
        config.false_alarm_probability / cells as f64,
    )
}

/// Prepare the 4,096-sample-per-period time grid for an external FFT backend.
pub fn prepare_acquisition_grid(
    samples: &[Sample],
    rate: f64,
    config: AcquisitionConfig,
) -> Result<Vec<Sample>, AcquisitionError> {
    let required = config.required_samples(rate)?;
    let samples = samples
        .get(..required)
        .ok_or(AcquisitionError::ShortCapture { required })?;
    acquisition_grid(samples, rate, config.periods)
}

/// Reduce powers from the 32-PRN WGSL batch. Rows use the same score and
/// separated-sidelobe checks as the CPU search.
pub fn reduce_acquisition_grid(
    powers: &[f32],
    config: AcquisitionConfig,
) -> Result<AcquisitionResult, AcquisitionError> {
    config.required_samples(4_000_000.0)?;
    let half = (config.max_doppler_hz / config.doppler_step_hz) as i32;
    let frequencies: Vec<i32> = (-half..=half)
        .map(|index| (i64::from(index) * i64::from(config.doppler_step_hz)) as i32)
        .collect();
    let stride = frequencies.len() * DELAY_BINS;
    if powers.len() != 32 * stride {
        return Err(AcquisitionError::InvalidSearch);
    }
    if powers
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err(AcquisitionError::NonFiniteSample);
    }
    let threshold = detection_threshold(config, 32);
    let mut candidates = Vec::with_capacity(32);
    let mut channel = Channel {
        code_spectrum: Vec::new(),
        power: vec![0.0; DELAY_BINS],
        peak_to_sidelobe: 0.0,
        best: AcquisitionPeak {
            prn: 0,
            code_delay_chips: 0.0,
            doppler_hz: 0.0,
            peak_to_mean: 0.0,
        },
    };
    for (index, plane) in powers.chunks_exact(stride).enumerate() {
        channel.best = AcquisitionPeak {
            prn: (index + 1) as u8,
            code_delay_chips: 0.0,
            doppler_hz: 0.0,
            peak_to_mean: 0.0,
        };
        channel.peak_to_sidelobe = 0.0;
        for (row, &frequency) in plane.as_chunks::<DELAY_BINS>().0.iter().zip(&frequencies) {
            channel.power.copy_from_slice(row);
            score_row(&mut channel, frequency, &mut None);
        }
        candidates.push((channel.best, channel.peak_to_sidelobe));
    }
    let detections = filter_peaks(candidates, threshold);
    Ok(AcquisitionResult {
        detections,
        threshold,
        surface: None,
    })
}

fn decimate_grid(samples: &[Sample], scale: f64, stride: f64, count: usize) -> Vec<Sample> {
    const PHASES: usize = 32;
    let half = (8.0 * stride).ceil() as isize;
    let cutoff = 0.45 / stride;
    let filters: Vec<Vec<f64>> = (0..PHASES)
        .map(|phase| {
            let fraction = phase as f64 / PHASES as f64;
            let mut taps: Vec<_> = (-half..=half)
                .map(|tap| {
                    let x = tap as f64 - fraction;
                    let moment = TAU * cutoff * x;
                    let sinc = if x == 0.0 {
                        2.0 * cutoff
                    } else {
                        moment.sin() / (std::f64::consts::PI * x)
                    };
                    let angle = std::f64::consts::PI * x / (half as f64 + 1.0);
                    sinc * (0.42 + 0.50 * angle.cos() + 0.08 * (2.0 * angle).cos())
                })
                .collect();
            let normalization = scale / taps.iter().sum::<f64>();
            for tap in &mut taps {
                *tap *= normalization;
            }
            taps
        })
        .collect();

    (0..count)
        .map(|index| {
            let time = index as f64 * stride;
            let centre = time.floor() as isize;
            let phase = ((time - centre as f64) * PHASES as f64) as usize;
            let mut output = [0.0; 2];
            for (index, &weight) in filters[phase].iter().enumerate() {
                let source =
                    (centre + index as isize - half).clamp(0, samples.len() as isize - 1) as usize;
                let [i, q] = samples[source];
                output[0] += weight * f64::from(i);
                output[1] += weight * f64::from(q);
            }
            output.map(|value| value as f32)
        })
        .collect()
}

fn filter_peaks(
    candidates: impl IntoIterator<Item = (AcquisitionPeak, f64)>,
    threshold: f64,
) -> Vec<AcquisitionPeak> {
    let candidates: Vec<_> = candidates.into_iter().collect();
    // A strong channel can raise the cross-correlation floor for other PRNs.
    // Near the noise floor the search-wide threshold is the more useful test.
    let test_shape = candidates.len() > 1
        && candidates
            .iter()
            .any(|(peak, _)| peak.peak_to_mean >= 8.0 * threshold);
    let mut detections: Vec<_> = candidates
        .into_iter()
        .filter(|(peak, shape)| peak.peak_to_mean >= threshold && (!test_shape || *shape >= 2.0))
        .map(|(peak, _)| peak)
        .collect();
    detections.sort_by(|a, b| b.peak_to_mean.total_cmp(&a.peak_to_mean));
    detections
}
