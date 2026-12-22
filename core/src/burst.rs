//! Local GPS L1 C/A measurements on separated bursts from a continuous sample clock.

use crate::{AcquisitionPeak, CA_CODE_LENGTH, GPS_L1_HZ, Sample, ca_code};
use std::f64::consts::TAU;

const LENGTH: f64 = CA_CODE_LENGTH as f64;
const CHIP_RATE: f64 = LENGTH * 1000.0;
const SPACING: f64 = 0.30;
type Phasor = [f64; 2];

fn rotate([i, q]: Phasor, [c, s]: Phasor) -> Phasor {
    [i * c - q * s, i * s + q * c]
}

fn rotation(cycles: f64) -> Phasor {
    let (s, c) = (TAU * cycles).sin_cos();
    [c, s]
}

#[derive(Default, Clone, Copy)]
struct Block {
    taps: [Phasor; 3],
    mid: f64,
    period: usize,
}

// Search the residual carrier and a possible LNAV sign change jointly.
// Only a code boundary can carry a transition. Each <=20 ms burst has
// at most one. Prefix sums give all split hypotheses in one pass.
fn coherent(blocks: &[Block], hz: f64) -> (f64, usize) {
    let mut prefixes = [[0.0; 2]; 23];
    for b in blocks {
        let [i, q] = rotate(b.taps[1], rotation(-hz * b.mid));
        prefixes[b.period + 1][0] += i;
        prefixes[b.period + 1][1] += q;
    }
    let n = blocks.last().unwrap().period + 1;
    for j in 1..=n {
        prefixes[j][0] += prefixes[j - 1][0];
        prefixes[j][1] += prefixes[j - 1][1];
    }
    let [i, q] = prefixes[n];
    let mut best = (i * i + q * q, n);
    for (k, &[a, b]) in prefixes.iter().enumerate().take(n).skip(1) {
        let power = (2.0 * a - i).powi(2) + (2.0 * b - q).powi(2);
        if power > best.0 {
            best = (power, k);
        }
    }
    best
}

pub(crate) fn refine(
    samples: &[Sample],
    rate: f64,
    seed: AcquisitionPeak,
    span: f64,
) -> Option<AcquisitionPeak> {
    let code = ca_code(seed.prn)?;
    let mut carrier = [1.0, 0.0];
    let step = rotation(-seed.doppler_hz / rate);
    let mut phase = (-seed.code_delay_chips).rem_euclid(LENGTH) % LENGTH;
    let code_step = CHIP_RATE * (1.0 + seed.doppler_hz / GPS_L1_HZ) / rate;
    let mut blocks = Vec::with_capacity(90);
    let mut start = 0;
    let mut block = Block::default();
    let mut energy = 0.0;
    for (index, &[i, q]) in samples.iter().enumerate() {
        let [i, q] = rotate([f64::from(i), f64::from(q)], carrier);
        energy += i * i + q * q;
        carrier = rotate(carrier, step);
        let taps = [
            (phase + SPACING) as usize % CA_CODE_LENGTH,
            phase as usize,
            if phase < SPACING {
                CA_CODE_LENGTH - 1
            } else {
                (phase - SPACING) as usize
            },
        ];
        for (corr, chip) in block.taps.iter_mut().zip(taps) {
            let sign = f64::from(code[chip]);
            corr[0] += i * sign;
            corr[1] += q * sign;
        }
        phase += code_step;
        let boundary = phase >= LENGTH;
        if boundary || (index + 1 - start) as f64 >= rate * 0.00025 || index + 1 == samples.len() {
            block.mid = 0.5 * (index + start) as f64 / rate;
            blocks.push(block);
            if boundary {
                phase -= LENGTH;
            }
            start = index + 1;
            block = Block {
                period: block.period + usize::from(boundary),
                ..Block::default()
            };
        }
    }
    if energy <= 0.0 || !energy.is_finite() || block.period > 21 {
        return None;
    }
    let spacing = 0.25 * rate / samples.len() as f64;
    let bins = (span / spacing).ceil() as i32;
    let mut best = (0.0, 0.0, 0);
    for k in -bins..=bins {
        let hz = k as f64 * spacing;
        let (power, edge) = coherent(&blocks, hz);
        if power > best.0 {
            best = (power, hz, edge);
        }
    }
    let mut delta = spacing;
    for _ in 0..4 {
        delta *= 0.5;
        let center = best.1;
        for hz in [center - delta, center + delta] {
            let (power, edge) = coherent(&blocks, hz);
            if power > best.0 {
                best = (power, hz, edge);
            }
        }
    }
    let snr = best.0 / energy;
    if snr < 16.0 {
        return None;
    }
    let mut taps = [[0.0; 2]; 3];
    for b in blocks {
        let change = if b.period >= best.2 { 0.5 } else { 0.0 };
        let angle = rotation(change - best.1 * b.mid);
        for (sum, tap) in taps.iter_mut().zip(b.taps) {
            let [i, q] = rotate(tap, angle);
            sum[0] += i;
            sum[1] += q;
        }
    }
    let [early, late] = [taps[0], taps[2]].map(|[i, q]| i * taps[1][0] + q * taps[1][1]);
    if early + late <= 0.0 {
        return None;
    }
    let innovation = (1.0 - SPACING) * (late - early) / (early + late);
    if !innovation.is_finite() || innovation.abs() > 0.45 {
        return None;
    }
    Some(AcquisitionPeak {
        prn: seed.prn,
        code_delay_chips: (seed.code_delay_chips + innovation).rem_euclid(LENGTH),
        doppler_hz: seed.doppler_hz + best.1,
        peak_to_mean: snr * rate / (1000.0 * samples.len() as f64),
    })
}

use crate::snapshot::{cold_peaks, solve_cold, solve_peaks};
use crate::{AcquisitionConfig, AcquisitionError, Fix, GPS_WEEK_SECONDS, RinexNav, SnapshotError};

#[derive(Clone)]
pub struct BurstReceiver {
    rate: f64,
    nav: RinexNav,
    week: i32,
    tow: f64,
    search: AcquisitionConfig,
    tropo: bool,
    prior: Option<History>,
    clock: Option<f64>,
    cadence: ClockCadence,
}

#[derive(Clone)]
struct History {
    sample: u64,
    position: [f64; 3],
    peaks: Vec<AcquisitionPeak>,
    age: u32,
    tow: f64,
}

#[derive(Clone)]
pub struct BurstFix {
    pub fix: Fix,
    pub gps_week: i32,
    /// Full FFT search performed for this burst, including reacquisition.
    pub acquired: bool,
    /// Unsmoothed code update on the same PRNs, before Doppler smoothing.
    pub unsmoothed_ecef_m: Option<[f64; 3]>,
    pub free_time_ecef_m: [f64; 3],
}

fn predict(peak: AcquisitionPeak, seconds: f64, hz: f64) -> f64 {
    (peak.code_delay_chips - seconds * CHIP_RATE * (1.0 + hz / GPS_L1_HZ)).rem_euclid(LENGTH)
}

fn blend(
    last: AcquisitionPeak,
    current: AcquisitionPeak,
    seconds: f64,
    count: u32,
) -> AcquisitionPeak {
    let forecast = predict(last, seconds, 0.5 * (last.doppler_hz + current.doppler_hz));
    let delta =
        (current.code_delay_chips - forecast + LENGTH / 2.0).rem_euclid(LENGTH) - LENGTH / 2.0;
    let gain = 1.0 / f64::from(count.clamp(1, 6));
    AcquisitionPeak {
        code_delay_chips: (forecast + delta * gain).rem_euclid(LENGTH),
        peak_to_mean: last.peak_to_mean + gain * (current.peak_to_mean - last.peak_to_mean),
        ..current
    }
}

impl BurstReceiver {
    /// TOW describes sample zero. Gaps must preserve the original sample clock.
    pub fn new(
        rate: f64,
        nav: RinexNav,
        week: i32,
        tow: f64,
        search: AcquisitionConfig,
        tropo: bool,
    ) -> Result<Self, SnapshotError> {
        search
            .required_samples(rate)
            .map_err(SnapshotError::Acquisition)?;
        if week < 0 || !(0.0..GPS_WEEK_SECONDS).contains(&tow) {
            return Err(SnapshotError::InvalidTime);
        }
        Ok(Self {
            rate,
            nav,
            week,
            tow,
            search,
            tropo,
            prior: None,
            clock: None,
            cadence: ClockCadence::Staggered,
        })
    }

    /// Select the planned spacing before collecting probes.
    pub fn set_clock_cadence(&mut self, cadence: ClockCadence) {
        self.cadence = cadence;
    }

    /// Consume one disjoint window. A missing fix never returns the last position.
    pub fn push(&mut self, sample: u64, samples: &[Sample]) -> Result<BurstFix, SnapshotError> {
        let required = self
            .search
            .required_samples(self.rate)
            .map_err(SnapshotError::Acquisition)?;
        let window = samples.get(..required).ok_or(SnapshotError::Acquisition(
            AcquisitionError::ShortCapture { required },
        ))?;
        if window.iter().flatten().any(|v| !v.is_finite()) {
            return Err(SnapshotError::Acquisition(
                AcquisitionError::NonFiniteSample,
            ));
        }
        if self
            .prior
            .as_ref()
            .is_some_and(|prior| sample.saturating_sub(prior.sample) < required as u64)
        {
            return Err(SnapshotError::InvalidTime);
        }
        let time = self.tow + sample as f64 / self.rate;
        let week = self
            .week
            .checked_add((time / GPS_WEEK_SECONDS).floor() as i32)
            .ok_or(SnapshotError::InvalidTime)?;
        let tow = time.rem_euclid(GPS_WEEK_SECONDS);
        let mut age = 1;
        let mut raw = None;
        let mut warm = None;
        if let Some(prior) = &self.prior {
            let dt = (sample - prior.sample) as f64 / self.rate;
            if dt <= 3.0 {
                let mut fresh = Vec::new();
                let mut fused = Vec::new();
                for &last in &prior.peaks {
                    let seed = AcquisitionPeak {
                        code_delay_chips: predict(last, dt, last.doppler_hz),
                        ..last
                    };
                    if let Some(measured) = refine(window, self.rate, seed, 60.0)
                        && (measured.doppler_hz - last.doppler_hz).abs() < 60.0
                        && self.nav.ephemeris(last.prn, week, tow).is_some()
                    {
                        fresh.push(measured);
                        fused.push(blend(last, measured, dt, prior.age + 1));
                    }
                }
                if let Ok(sol) = solve_peaks(
                    fused,
                    &self.nav,
                    week,
                    tow,
                    self.tropo,
                    Some(prior.position),
                    false,
                ) {
                    raw = solve_peaks(
                        fresh,
                        &self.nav,
                        week,
                        tow,
                        self.tropo,
                        Some(prior.position),
                        false,
                    )
                    .ok()
                    .map(|v| v.fix.ecef_m);
                    warm = Some(sol);
                    age = (prior.age + 1).min(6);
                }
            }
        }
        let acquired = warm.is_none();
        let solution = match warm {
            Some(sol) => sol,
            None => {
                let peaks = cold_peaks(window, self.rate, &self.nav, week, tow, self.search, true)?;
                let sol = solve_cold(peaks, &self.nav, week, tow, self.tropo)?;
                raw = Some(sol.fix.ecef_m);
                sol
            }
        };
        let free_time_ecef_m = solution.fix.ecef_m;
        let solution = if let Some(offset) = self.clock {
            solve_peaks(
                solution.peaks,
                &self.nav,
                week,
                tow + offset,
                self.tropo,
                Some(solution.fix.ecef_m),
                true,
            )?
        } else {
            solution
        };
        // Follow small reference-clock drift before it can accumulate into
        // an integer-millisecond slip over a long file.
        if self.clock.is_some() {
            self.clock = Some(crate::wrap_week(solution.fix.gps_tow_seconds - time));
        }
        self.prior = Some(History {
            tow: solution.fix.gps_tow_seconds,
            sample,
            position: solution.fix.ecef_m,
            peaks: solution.peaks,
            age,
        });
        let week = week
            .checked_add(((tow - solution.fix.gps_tow_seconds) / GPS_WEEK_SECONDS).round() as i32)
            .ok_or(SnapshotError::InvalidTime)?;
        Ok(BurstFix {
            fix: solution.fix,
            gps_week: week,
            acquired,
            unsmoothed_ecef_m: raw,
            free_time_ecef_m,
        })
    }
}

// 80 short probes span a single predicted subframe boundary. A non-integer
// cadence moves their centres through the 1 ms code and 20 ms symbol grids.
const PROBES: usize = 80;

#[derive(Clone, Copy, Debug)]
pub enum ClockCadence {
    /// 4.9 ms separates adjacent probe starts.
    Staggered,
    /// 5 ms, exactly four probes per symbol, for controlled comparisons.
    Synchronous,
}

pub struct ClockReport {
    pub score: f64,
    pub margin: f64,
    pub shift_ms: i32,
    pub accepted: bool,
    /// Candidate after the score and geometry tests, before checking for ties.
    pub candidate_tow_seconds: Option<f64>,
    pub profile: Vec<(i32, f64)>,
}

impl BurstReceiver {
    /// Absolute sample starts and sample count for a single optional offline
    /// calibration after the first solve. The requested probes can lie ahead.
    pub fn clock_plan(&self, total: u64) -> Option<(Vec<u64>, usize)> {
        let prior = self.prior.as_ref()?;
        let first = ((prior.tow + 0.1) / 6.0).ceil() * 6.0 - prior.tow + 0.075 - 0.136;
        let width = (self.rate * 0.00025).round() as usize;
        let spacing = match self.cadence {
            ClockCadence::Staggered => 0.0049,
            ClockCadence::Synchronous => 0.005,
        };
        prior.sample.checked_add((7.0 * self.rate) as u64)?;
        let starts: Vec<_> = (0..PROBES)
            .map(|k| prior.sample + ((first + k as f64 * spacing) * self.rate).round() as u64)
            .collect();
        (starts[PROBES - 1] + width as u64 <= total).then_some((starts, width))
    }

    /// Match the last two zero bits of word 10 and the next TLM preamble.
    /// Input is exactly the concatenation of the requested raw windows.
    pub fn calibrate(
        &mut self,
        first: &mut BurstFix,
        total: u64,
        bytes: &[u8],
        format: crate::SampleFormat,
        if_hz: f64,
    ) -> Option<ClockReport> {
        let (starts, width) = self.clock_plan(total)?;
        let prior = self.prior.as_ref()?;
        if bytes.len() != PROBES * width * format.frame_bytes()
            || first.fix.gps_tow_seconds != prior.tow
        {
            return None;
        }
        let mut windows = Vec::new();
        for (&start, raw) in starts
            .iter()
            .zip(bytes.chunks_exact(width * format.frame_bytes()))
        {
            let mut decoder = crate::RawDecoder::new(format, self.rate, if_hz).ok()?;
            decoder.push(raw, &mut windows).ok()?;
            // Restore absolute mixer phase across the skipped IF samples.
            let phase = rotation(-if_hz * (start - prior.sample) as f64 / self.rate);
            let len = windows.len();
            for sample in &mut windows[len - width..] {
                *sample = rotate(sample.map(f64::from), phase).map(|v| v as f32);
            }
        }
        let boundary = ((prior.tow + 0.1) / 6.0).ceil() * 6.0;
        let mut evidence = Vec::new();
        for peak in &prior.peaks {
            let eph = self.nav.ephemeris(peak.prn, first.gps_week, prior.tow)?;
            let (sv, clock) = eph.position_and_clock(prior.tow - 0.075);
            let range =
                crate::position::norm(std::array::from_fn(|axis| sv[axis] - prior.position[axis]));
            let phase_ms = peak.code_delay_chips / LENGTH;
            let tx = ((prior.tow - boundary - range / crate::SPEED_OF_LIGHT + clock) * 1000.0
                + phase_ms)
                .round()
                - phase_ms;
            let code = ca_code(peak.prn)?;
            let mut previous = None;
            for (&start, pulse) in starts.iter().zip(windows.chunks_exact(width)) {
                let dt = (start - prior.sample) as f64 / self.rate;
                let mut phase = (-predict(*peak, dt, peak.doppler_hz)).rem_euclid(LENGTH);
                let mut carrier = rotation(-peak.doppler_hz * dt);
                let step = rotation(-peak.doppler_hz / self.rate);
                let mut sum = [0.0, 0.0];
                for &sample in pulse {
                    let [i, q] = rotate(sample.map(f64::from), carrier);
                    let sign = f64::from(code[phase as usize % CA_CODE_LENGTH]);
                    sum[0] += sign * i;
                    sum[1] += sign * q;
                    phase += CHIP_RATE * (1.0 + peak.doppler_hz / GPS_L1_HZ) / self.rate;
                    carrier = rotate(carrier, step);
                }
                let mid = tx
                    + 1000.0
                        * (dt + 0.5 * width as f64 / self.rate)
                        * (1.0 + peak.doppler_hz / GPS_L1_HZ);
                let length = sum[0].hypot(sum[1]);
                if length <= 0.0 {
                    previous = None;
                    continue;
                }
                let [i, q] = sum.map(|v| v / length);
                if let Some((t, a, b)) = previous {
                    evidence.push((t, mid, a * i + b * q));
                }
                previous = Some((mid, i, q));
            }
        }
        let mut report = score_clock(&evidence)?;
        if report.accepted {
            let target = prior.tow + f64::from(report.shift_ms) * 0.001;
            if let Ok(sol) = solve_peaks(
                prior.peaks.clone(),
                &self.nav,
                first.gps_week,
                target,
                self.tropo,
                Some(prior.position),
                true,
            ) {
                report.candidate_tow_seconds = Some(sol.fix.gps_tow_seconds);
                // Equal scores at neighbouring shifts are unobservable timing
                // differences. Never let the sort order resolve the clock.
                if !unique_maximum(&report) {
                    report.accepted = false;
                    return Some(report);
                }
                self.clock = Some(crate::wrap_week(
                    sol.fix.gps_tow_seconds - (self.tow + prior.sample as f64 / self.rate),
                ));
                first.gps_week = first.gps_week.checked_add(
                    ((prior.tow - sol.fix.gps_tow_seconds) / GPS_WEEK_SECONDS).round() as i32,
                )?;
                first.fix = sol.fix;
                let history = self.prior.as_mut()?;
                history.tow = first.fix.gps_tow_seconds;
                history.position = first.fix.ecef_m;
            } else {
                report.accepted = false;
            }
        }
        Some(report)
    }
}

fn unique_maximum(report: &ClockReport) -> bool {
    !report
        .profile
        .iter()
        .any(|&(shift, value)| shift != report.shift_ms && report.score - value < 1e-10)
}

fn score_clock(evidence: &[(f64, f64, f64)]) -> Option<ClockReport> {
    // Compare adjacent prompts. Constant carrier phase and global polarity
    // cancel. Ignore the unknown symbols outside the ten-bit template.
    fn sign(ms: f64) -> Option<f64> {
        if !(-40.0..160.0).contains(&ms) {
            return None;
        }
        let index = ((ms + 40.0) / 20.0).floor() as u32;
        Some(if (0x8b_u32 >> (9 - index)) & 1 == 1 {
            -1.0
        } else {
            1.0
        })
    }
    let mut scores = Vec::new();
    for shift in -80_i32..=80 {
        let mut sum = 0.0;
        let mut count = 0;
        for &(t, u, similarity) in evidence {
            if let (Some(a), Some(b)) = (sign(t + f64::from(shift)), sign(u + f64::from(shift))) {
                sum += similarity * a * b;
                count += 1;
            }
        }
        if count >= 120 {
            scores.push((shift, sum / f64::from(count)));
        }
    }
    let &(shift_ms, score) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let competitor = scores
        .iter()
        .filter(|(s, _)| s.abs_diff(shift_ms) > 4)
        .map(|v| v.1)
        .max_by(f64::total_cmp)?;
    let margin = score - competitor;
    Some(ClockReport {
        shift_ms,
        score,
        margin,
        candidate_tow_seconds: None,
        profile: scores,
        accepted: score > 0.6 && margin > 0.06 && shift_ms.abs() < 79,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(delay: f64, doppler: f64) -> AcquisitionPeak {
        AcquisitionPeak {
            prn: 12,
            code_delay_chips: delay,
            doppler_hz: doppler,
            peak_to_mean: 40.0,
        }
    }

    #[test]
    fn circular_fusion_crosses_the_code_seam() {
        let next = blend(seed(1022.9, 0.0), seed(0.2, 0.0), 1.0, 2);
        assert!((next.code_delay_chips - 0.05).abs() < 1e-8);
        assert!((predict(seed(0.0, 1540.0), 1.0, 1540.0) - 1022.0).abs() < 1e-8);
    }

    #[test]
    fn joint_refinement_handles_one_data_transition() {
        let rate = 4e6;
        let code = ca_code(12).unwrap();
        let samples: Vec<Sample> = (0..32000)
            .map(|i| {
                let t = i as f64 / rate;
                let phase = t * CHIP_RATE * (1.0 + 1724.0 / GPS_L1_HZ) - 1011.91;
                let sign = if phase >= 3.0 * LENGTH { -1.0 } else { 1.0 };
                rotation(1724.0 * t + 0.33)
                    .map(|v| (sign * v) as f32 * f32::from(code[phase.rem_euclid(LENGTH) as usize]))
            })
            .collect();
        let refined = refine(&samples, rate, seed(1011.8, 1750.0), 200.0).unwrap();
        assert!((refined.doppler_hz - 1724.0).abs() < 2.0);
        assert!((refined.code_delay_chips - 1011.91).abs() < 0.01);
        assert!(refine(&[[0.0; 2]; 100], rate, seed(0.0, 0.0), 20.0).is_none());
    }

    #[test]
    fn sparse_clock_finds_signed_shifts_and_abstains_on_flat_data() {
        for shift in [-60, 0, 37] {
            let mut pairs = Vec::new();
            let bit = |ms: f64| {
                let i = ((ms + shift as f64 + 40.0) / 20.0).floor() as i32;
                if matches!(i, 2 | 6 | 8 | 9) {
                    -1.0
                } else {
                    1.0
                }
            };
            for sv in 0..7 {
                for k in 0..79 {
                    let t = -136.0 + sv as f64 * 0.79 + k as f64 * 4.9;
                    pairs.push((t, t + 4.9, bit(t) * bit(t + 4.9)));
                }
            }
            let report = score_clock(&pairs).unwrap();
            assert!(report.accepted);
            assert_eq!(report.shift_ms, shift);
            assert!(unique_maximum(&report));
            let mut tied = report;
            tied.profile.push((shift - 1, tied.score));
            assert!(!unique_maximum(&tied));
            for pair in &mut pairs {
                pair.2 = 1.0;
            }
            assert!(!score_clock(&pairs).unwrap().accepted);
            assert!(score_clock(&pairs[..50]).is_none());
        }
    }

    #[test]
    fn no_fix_for_bad_input_or_overlapping_windows() {
        let nav = RinexNav {
            records: vec![],
            ionosphere: None,
        };
        let mut receiver =
            BurstReceiver::new(4e6, nav, 2203, 10.0, AcquisitionConfig::default(), true).unwrap();
        assert!(receiver.clock_plan(40000000).is_none());
        assert!(matches!(
            receiver.push(0, &[]),
            Err(SnapshotError::Acquisition(
                AcquisitionError::ShortCapture { .. }
            ))
        ));
        let mut samples = vec![[0.0; 2]; 40000];
        samples[12][0] = f32::NAN;
        assert!(matches!(
            receiver.push(0, &samples),
            Err(SnapshotError::Acquisition(
                AcquisitionError::NonFiniteSample
            ))
        ));
        samples[12][0] = 0.0;
        receiver.prior = Some(History {
            sample: 300,
            position: [0.0; 3],
            peaks: vec![],
            age: 1,
            tow: 10.0,
        });
        assert!(matches!(
            receiver.push(40000, &samples),
            Err(SnapshotError::InvalidTime)
        ));
        assert!(matches!(
            receiver.push(40300, &samples),
            Err(SnapshotError::InsufficientSatellites)
        ));
    }
}
