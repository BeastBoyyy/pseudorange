//! Deterministic numerical IQ capture fixtures.

mod nav_fixture;
mod orbit_capture;

pub use orbit_capture::{OrbitCapture, write_orbit_capture};

use pseudorange_core::{CA_CODE_LENGTH, Sample, ca_code};
use std::f64::consts::TAU;
use std::fmt;
use std::io::{self, Write};

const CHIP_RATE: f64 = 1_023_000.0;

#[derive(Clone, Copy, Debug)]
pub struct CaptureConfig {
    pub sample_rate_hz: f64,
    pub sample_count: usize,
    pub seed: u64,
}

/// Parameters for a single constant-bit, constant-Doppler C/A channel.
#[derive(Clone, Copy, Debug)]
pub struct Signal {
    pub prn: u8,
    pub code_delay_chips: f64,
    pub doppler_hz: f64,
    pub cn0_db_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    InvalidRate,
    InvalidSignal(u8),
    CaptureTooLarge,
}

impl fmt::Display for CaptureError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRate => write!(out, "invalid fixture sample rate"),
            Self::InvalidSignal(prn) => write!(out, "invalid fixture parameters for PRN {prn}"),
            Self::CaptureTooLarge => write!(out, "cannot allocate the requested fixture"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// Render a short baseband fixture with independent, unit-power complex
/// Gaussian noise. C/N0 is referenced to that noise density at the sample rate.
pub fn render(config: CaptureConfig, signals: &[Signal]) -> Result<Vec<Sample>, CaptureError> {
    let sample_rate = config.sample_rate_hz;
    let chip_step = CHIP_RATE / sample_rate;
    if !sample_rate.is_finite() || sample_rate <= 0.0 || !chip_step.is_finite() {
        return Err(CaptureError::InvalidRate);
    }

    let mut samples = Vec::new();
    samples
        .try_reserve_exact(config.sample_count)
        .map_err(|_| CaptureError::CaptureTooLarge)?;
    let mut rng = Noise(config.seed);
    samples.resize_with(config.sample_count, || rng.complex_normal());

    let code_length = CA_CODE_LENGTH as f64;
    for signal in signals {
        let invalid = CaptureError::InvalidSignal(signal.prn);
        let chips = ca_code(signal.prn).ok_or(invalid)?;
        let amplitude = (10_f64.powf(signal.cn0_db_hz / 10.0) / sample_rate).sqrt();
        if !signal.code_delay_chips.is_finite()
            || !signal.doppler_hz.is_finite()
            || signal.doppler_hz.abs() >= sample_rate * 0.5
            || !signal.cn0_db_hz.is_finite()
            || amplitude >= f64::from(f32::MAX) / (signals.len() + 1) as f64
        {
            return Err(invalid);
        }
        let delay = signal.code_delay_chips.rem_euclid(code_length);
        let carrier_step = TAU * (signal.doppler_hz / sample_rate);
        for (index, sample) in samples.iter_mut().enumerate() {
            let chip_phase = (index as f64 * chip_step - delay).rem_euclid(code_length);
            // Floating-point remainder can round a tiny negative phase up to the period.
            let chip = chips[chip_phase as usize % CA_CODE_LENGTH];
            let (sin, cos) = (index as f64 * carrier_step).sin_cos();
            let signed_amplitude = f64::from(chip) * amplitude;
            sample[0] += (cos * signed_amplitude) as f32;
            sample[1] += (sin * signed_amplitude) as f32;
        }
    }
    Ok(samples)
}

/// Write headerless, little-endian interleaved I/Q float32 frames.
pub fn write_iq_f32(mut output: impl Write, samples: &[Sample]) -> io::Result<()> {
    let mut frame = [0; 8];
    for [i, q] in samples {
        frame[..4].copy_from_slice(&i.to_le_bytes());
        frame[4..].copy_from_slice(&q.to_le_bytes());
        output.write_all(&frame)?;
    }
    Ok(())
}

struct Noise(u64);

impl Noise {
    fn uniform(&mut self) -> f64 {
        // SplitMix64. The half-unit offset gives an open interval for Box–Muller.
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
        bits ^= bits >> 31;
        ((bits >> 12) as f64 + 0.5) / (1_u64 << 52) as f64
    }

    fn complex_normal(&mut self) -> Sample {
        let radius = (-self.uniform().ln()).sqrt();
        let (sin, cos) = (TAU * self.uniform()).sin_cos();
        [(radius * cos) as f32, (radius * sin) as f32]
    }
}
