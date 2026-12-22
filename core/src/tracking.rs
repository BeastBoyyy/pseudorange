//! Streaming code and carrier tracking for one acquired GPS L1 C/A PRN.

use crate::{AcquisitionPeak, CA_CODE_LENGTH, Sample, ca_code};
use std::f64::consts::TAU;
use std::fmt;

const CHIP_RATE: f64 = 1_023_000.0;

const PERIOD_S: f64 = 0.001;
const HALF_CHIPS: usize = 2 * CA_CODE_LENGTH;

// A half-chip index uniquely selects all three replicas, including the
// early and late taps across the period boundary.
fn replicas(code: &crate::CaCode) -> Box<[[f64; 3]]> {
    (0..HALF_CHIPS)
        .map(|i| {
            [(i + 1) % HALF_CHIPS, i, (i + HALF_CHIPS - 1) % HALF_CHIPS]
                .map(|tap| f64::from(code[tap / 2]))
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct TrackingEpoch {
    pub prn: u8,
    pub sequence: u64,
    /// Fractional capture sample at the end of this complete code period.
    pub end_sample: f64,
    pub early: Sample,
    pub prompt: Sample,
    pub late: Sample,
    pub doppler_hz: f64,
    pub carrier_cycles: f64,
    pub cn0_db_hz: f64,
    pub locked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidTrackingSeed;

impl fmt::Display for InvalidTrackingSeed {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "invalid sample rate or acquisition seed for tracking")
    }
}
impl std::error::Error for InvalidTrackingSeed {}

pub struct TrackingChannel {
    prn: u8,
    replicas: Box<[[f64; 3]]>,
    rate: f64,
    seen_samples: u64,
    epoch_samples: u32,
    discard_partial_epoch: bool,
    code_phase: f64,
    code_step: f64,
    code_rate_bias: f64,
    oscillator: [f64; 2],
    carrier_step: [f64; 2],
    carrier_hz: f64,
    tracked_hz: f64,
    carrier_cycles: f64,
    correlators: [[f64; 2]; 3],
    last_prompt: Option<[f64; 2]>,
    fll_vector: [f64; 2],
    epochs: u64,
    mean_power: f64,
    mean_squared_power: f64,
    mean_aligned_power: f64,
}

impl TrackingChannel {
    /// Seed the channel at capture sample zero using the acquisition delay.
    pub fn new(peak: AcquisitionPeak, sample_rate: f64) -> Result<Self, InvalidTrackingSeed> {
        if !(1_800_000.0..=50_000_000.0).contains(&sample_rate)
            || !peak.code_delay_chips.is_finite()
            || !peak.doppler_hz.is_finite()
            || peak.doppler_hz.abs() > 100_000.0
        {
            return Err(InvalidTrackingSeed);
        }
        let code = ca_code(peak.prn).ok_or(InvalidTrackingSeed)?;
        let length = CA_CODE_LENGTH as f64;
        // Acquisition backends use different floating-point FFT implementations.
        // Set the NCO on the same subchip lattice before its first sample.
        let delay = (peak.code_delay_chips.rem_euclid(length) * 1024.0).round() / 1024.0;
        let code_phase = (-delay).rem_euclid(length) % length;
        Ok(Self {
            prn: peak.prn,
            replicas: replicas(&code),
            rate: sample_rate,
            seen_samples: 0,
            epoch_samples: 0,
            discard_partial_epoch: code_phase != 0.0,
            code_phase,
            code_step: aiding_rate(peak.doppler_hz) / sample_rate,
            code_rate_bias: 0.0,
            oscillator: [1.0, 0.0],
            carrier_step: carrier_rotation(peak.doppler_hz, sample_rate),
            carrier_hz: peak.doppler_hz,
            tracked_hz: peak.doppler_hz,
            carrier_cycles: 0.0,
            correlators: [[0.0; 2]; 3],
            last_prompt: None,
            fll_vector: [0.0; 2],
            epochs: 0,
            mean_power: 0.0,
            mean_squared_power: 0.0,
            mean_aligned_power: 0.0,
        })
    }

    /// Consume the next consecutive chunk of finite complex baseband samples.
    pub fn push(&mut self, samples: &[Sample], output: &mut Vec<TrackingEpoch>) {
        let length = CA_CODE_LENGTH as f64;
        for &[i, q] in samples {
            let [i, q] = complex_product([f64::from(i), f64::from(q)], self.oscillator);
            let taps = self.replicas[(self.code_phase * 2.0) as usize];
            for (accumulator, chip) in self.correlators.iter_mut().zip(taps) {
                accumulator[0] += i * chip;
                accumulator[1] += q * chip;
            }

            self.oscillator = complex_product(self.oscillator, self.carrier_step);
            self.code_phase += self.code_step;
            self.seen_samples += 1;
            self.epoch_samples += 1;
            if self.code_phase >= length {
                self.code_phase -= length;
                let end_sample = self.seen_samples as f64 - self.code_phase / self.code_step;
                self.carrier_cycles += self.carrier_hz * f64::from(self.epoch_samples) / self.rate;
                if self.discard_partial_epoch {
                    self.discard_partial_epoch = false;
                } else {
                    output.push(self.finish_epoch(end_sample));
                }
                self.correlators = [[0.0; 2]; 3];
                self.epoch_samples = 0;
            }
        }
    }

    fn finish_epoch(&mut self, end_sample: f64) -> TrackingEpoch {
        let dt = f64::from(self.epoch_samples) / self.rate;
        let scale = f64::from(self.epoch_samples).recip();
        let taps = self.correlators.map(|value| value.map(|axis| axis * scale));
        let [early, prompt, late] = taps;
        let [i, q] = prompt;
        let power = i * i + q * q;
        let aligned_power = i * i - q * q;
        let phase_error = (2.0 * i * q).atan2(aligned_power) * 0.5;
        self.epochs += 1;

        // Squaring the phase difference removes BPSK sign transitions.
        if let Some([previous_i, previous_q]) = self.last_prompt {
            let dot = i * previous_i + q * previous_q;
            let cross = q * previous_i - i * previous_q;
            let differential = [dot * dot - cross * cross, 2.0 * dot * cross];
            let magnitude = (dot * dot + cross * cross).max(f64::MIN_POSITIVE);
            for (estimate, value) in self.fll_vector.iter_mut().zip(differential) {
                *estimate += 0.2 * (value / magnitude - *estimate);
            }
            if self.epochs <= 200 {
                let difference = self.fll_vector[1].atan2(self.fll_vector[0]) * 0.5;
                self.tracked_hz += 0.045 * difference / (TAU * dt);
            }
        }
        self.last_prompt = Some(prompt);
        let carrier_natural_frequency = 32.0;
        self.tracked_hz +=
            carrier_natural_frequency * carrier_natural_frequency * dt * phase_error / TAU;
        self.carrier_hz = self.tracked_hz + 1.414 * carrier_natural_frequency * phase_error / TAU;
        self.carrier_step = carrier_rotation(self.carrier_hz, self.rate);
        let amplitude = self.oscillator[0].hypot(self.oscillator[1]);
        self.oscillator = self.oscillator.map(|axis| axis / amplitude);

        let early_amplitude = early[0].hypot(early[1]);
        let late_amplitude = late[0].hypot(late[1]);
        let error = (early_amplitude - late_amplitude)
            / (early_amplitude + late_amplitude).max(f64::MIN_POSITIVE);
        self.code_rate_bias = (self.code_rate_bias + 9.0 * dt * error).clamp(-100.0, 100.0);
        self.code_step =
            (aiding_rate(self.tracked_hz) + self.code_rate_bias + 8.0 * error) / self.rate;

        let alpha = 1.0 / self.epochs.min(300) as f64;
        self.mean_power += alpha * (power - self.mean_power);
        self.mean_squared_power += alpha * (power * power - self.mean_squared_power);
        self.mean_aligned_power +=
            (1.0 / self.epochs.min(80) as f64) * (aligned_power - self.mean_aligned_power);
        let signal_power = (2.0 * self.mean_power.powi(2) - self.mean_squared_power)
            .max(0.0)
            .sqrt();
        let noise_power = (self.mean_power - signal_power).max(f64::MIN_POSITIVE);
        let cn0_db_hz = 10.0 * (signal_power / noise_power / PERIOD_S).log10();

        TrackingEpoch {
            prn: self.prn,
            sequence: self.epochs,
            end_sample,
            early: early.map(|axis| axis as f32),
            prompt: prompt.map(|axis| axis as f32),
            late: late.map(|axis| axis as f32),
            doppler_hz: self.tracked_hz,
            carrier_cycles: self.carrier_cycles,
            cn0_db_hz,
            locked: self.epochs >= 100
                && cn0_db_hz >= 29.0
                && self.mean_aligned_power >= 0.25 * self.mean_power,
        }
    }
}

fn carrier_rotation(hz: f64, sample_rate: f64) -> [f64; 2] {
    let (sin, cos) = (-TAU * hz / sample_rate).sin_cos();
    [cos, sin]
}

fn complex_product([ar, ai]: [f64; 2], [br, bi]: [f64; 2]) -> [f64; 2] {
    [ar * br - ai * bi, ar * bi + ai * br]
}

fn aiding_rate(doppler_hz: f64) -> f64 {
    CHIP_RATE * (1.0 + doppler_hz / crate::GPS_L1_HZ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replica_table_matches_three_circular_taps() {
        for prn in 1..=32 {
            let code = ca_code(prn).unwrap();
            let table = replicas(&code);
            for i in 0..HALF_CHIPS {
                for part in [0.0, 0.125, 0.499999] {
                    let phase = i as f64 / 2.0 + part;
                    let expected = [0.5, 0.0, -0.5].map(|offset| {
                        f64::from(code[(phase + offset).rem_euclid(CA_CODE_LENGTH as f64) as usize])
                    });
                    assert_eq!(table[(2.0 * phase) as usize], expected);
                }
            }
        }
    }
}
