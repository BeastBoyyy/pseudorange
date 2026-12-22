use pseudorange_core::{
    AcquisitionConfig, AcquisitionPeak, AcquisitionResult, Navigator, RawDecoder, Receiver, Sample,
    SampleFormat, TrackingEpoch, ca_code, detection_threshold, prepare_acquisition_grid,
};
use wasm_bindgen::prelude::*;

/// Converts raw capture bytes to interleaved complex baseband samples.
#[wasm_bindgen]
pub struct CaptureDecoder {
    inner: RawDecoder,
}

#[wasm_bindgen]
impl CaptureDecoder {
    #[wasm_bindgen(constructor)]
    pub fn new(format: &str, sample_rate_hz: f64, if_hz: f64) -> Result<CaptureDecoder, JsError> {
        let inner = RawDecoder::new(format.parse()?, sample_rate_hz, if_hz)?;
        Ok(Self { inner })
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<f32>, JsError> {
        let mut samples = Vec::new();
        self.inner.push(bytes, &mut samples)?;
        Ok(samples.into_iter().flatten().collect())
    }

    pub fn finish(&self) -> Result<(), JsError> {
        Ok(self.inner.finish()?)
    }
}

use pseudorange_core::RinexNav;

/// Chunk-fed receiver shared with the CLI. JS passes file bytes and receives
/// tracking epochs without retaining the whole capture in linear memory.
#[wasm_bindgen]
pub struct BrowserReceiver {
    decoder: RawDecoder,
    receiver: Receiver,
    navigator: Navigator,
    samples: Vec<Sample>,
    epochs: Vec<TrackingEpoch>,
    frames: Vec<f64>,
}

#[wasm_bindgen]
impl BrowserReceiver {
    #[wasm_bindgen(constructor)]
    pub fn new(
        format: &str,
        sample_rate_hz: f64,
        if_hz: f64,
        gps_week: i32,
        rinex: &str,
        surface_prn: u8,
    ) -> Result<BrowserReceiver, JsError> {
        if gps_week < 0 {
            return Err(JsError::new("GPS week must be nonnegative"));
        }
        let aid = if rinex.trim().is_empty() {
            None
        } else {
            Some(RinexNav::parse(rinex)?)
        };
        let config = browser_search();
        Ok(Self {
            decoder: RawDecoder::new(format.parse()?, sample_rate_hz, if_hz)?,
            receiver: Receiver::new(
                sample_rate_hz,
                config,
                (1..=32).collect(),
                (surface_prn != 0).then_some(surface_prn),
            )?,
            navigator: Navigator::new(sample_rate_hz, gps_week, aid),
            samples: Vec::new(),
            epochs: Vec::new(),
            frames: Vec::new(),
        })
    }

    /// Initialize the streaming tracker with [PRN, delay, Doppler, score] from WebGPU.
    pub fn seed(&mut self, peaks: &[f64]) -> Result<(), JsError> {
        let (rows, tail) = peaks.as_chunks::<4>();
        if !tail.is_empty() || rows.len() > 32 {
            return Err(JsError::new("invalid GPU acquisition records"));
        }
        let mut selected = [false; 33];
        let mut detections = Vec::with_capacity(rows.len());
        for &[prn, code_delay_chips, doppler_hz, peak_to_mean] in rows {
            if !prn.is_finite()
                || prn.fract() != 0.0
                || !(1.0..=32.0).contains(&prn)
                || !peak_to_mean.is_finite()
                || std::mem::replace(&mut selected[prn as usize], true)
            {
                return Err(JsError::new("invalid GPU acquisition peak"));
            }
            detections.push(AcquisitionPeak {
                prn: prn as u8,
                code_delay_chips,
                doppler_hz,
                peak_to_mean,
            });
        }
        self.receiver.seed(AcquisitionResult {
            detections,
            threshold: browser_threshold(),
            surface: None,
        })?;
        Ok(())
    }

    /// Return one record per tracking epoch, encoded as 12 numbers.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<f64>, JsError> {
        self.samples.clear();
        self.epochs.clear();
        self.decoder.push(bytes, &mut self.samples)?;
        self.receiver.push(&self.samples, &mut self.epochs)?;
        let mut updates = Vec::with_capacity(self.epochs.len() * 12);
        for &epoch in &self.epochs {
            updates.extend([
                f64::from(epoch.prn),
                epoch.end_sample,
                epoch.doppler_hz,
                epoch.cn0_db_hz,
                f64::from(u8::from(epoch.locked)),
                f64::from(epoch.early[0]),
                f64::from(epoch.early[1]),
                f64::from(epoch.prompt[0]),
                f64::from(epoch.prompt[1]),
                f64::from(epoch.late[0]),
                f64::from(epoch.late[1]),
                epoch.carrier_cycles,
            ]);
            if let Some(frame) = self.navigator.push(epoch) {
                self.frames.extend([
                    f64::from(epoch.prn),
                    f64::from(frame.id),
                    f64::from(frame.next_tow_seconds),
                    frame.end_sample,
                ]);
                self.frames.extend(frame.words.map(f64::from));
            }
        }
        Ok(updates)
    }

    /// Return acquisitions as [PRN, delay chips, Doppler Hz, score] records.
    pub fn acquisitions(&self) -> Vec<f64> {
        self.receiver.acquisition().map_or_else(Vec::new, |search| {
            search
                .detections
                .iter()
                .flat_map(|peak| {
                    [
                        f64::from(peak.prn),
                        peak.code_delay_chips,
                        peak.doppler_hz,
                        peak.peak_to_mean,
                    ]
                })
                .collect()
        })
    }

    pub fn has_acquisition(&self) -> bool {
        self.receiver.acquisition().is_some()
    }

    pub fn surface_power(&self) -> Vec<f32> {
        self.receiver
            .acquisition()
            .and_then(|search| search.surface.as_ref())
            .map_or_else(Vec::new, |surface| surface.normalized_power.clone())
    }

    pub fn surface_frequencies(&self) -> Vec<i32> {
        self.receiver
            .acquisition()
            .and_then(|search| search.surface.as_ref())
            .map_or_else(Vec::new, |surface| surface.doppler_hz.clone())
    }

    /// Drain [PRN, ID, next TOW, end sample, 10 dewhitened words] records.
    pub fn take_frames(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.frames)
    }

    pub fn fix(&self) -> Result<BrowserFix, JsError> {
        let (gps_week, fix) = self.navigator.fix()?;
        Ok(browser_fix(gps_week, fix))
    }

    pub fn finish(&self) -> Result<(), JsError> {
        self.decoder.finish()?;
        if !self.has_acquisition() {
            return Err(JsError::new("capture ends before the acquisition window"));
        }
        Ok(())
    }
}

#[wasm_bindgen]
pub struct BrowserFix {
    pub gps_week: i32,
    pub tow_seconds: f64,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub altitude_m: f64,
    pub clock_bias_m: f64,
    ecef: [f64; 3],
    velocity: Vec<f64>,
    iterations: Vec<f64>,
    residuals: Vec<f64>,
    sky: Vec<f64>,
}

#[wasm_bindgen]
impl BrowserFix {
    pub fn ecef_m(&self) -> Vec<f64> {
        self.ecef.to_vec()
    }

    pub fn velocity_mps(&self) -> Vec<f64> {
        self.velocity.clone()
    }

    pub fn iterations(&self) -> Vec<f64> {
        self.iterations.clone()
    }

    pub fn sky(&self) -> Vec<f64> {
        self.sky.clone()
    }

    pub fn residuals(&self) -> Vec<f64> {
        self.residuals.clone()
    }
}

fn browser_search() -> AcquisitionConfig {
    AcquisitionConfig {
        doppler_step_hz: 250,
        ..AcquisitionConfig::default()
    }
}

#[wasm_bindgen]
pub fn browser_threshold() -> f64 {
    detection_threshold(browser_search(), 32)
}

#[wasm_bindgen]
pub fn acquisition_bytes(format: &str, sample_rate_hz: f64) -> Result<usize, JsError> {
    let format: SampleFormat = format.parse()?;
    Ok(browser_search().required_samples(sample_rate_hz)? * format.frame_bytes())
}

#[wasm_bindgen]
pub fn prepare_gpu_grid(
    format: &str,
    sample_rate_hz: f64,
    if_hz: f64,
    bytes: &[u8],
) -> Result<Vec<f32>, JsError> {
    let required = acquisition_bytes(format, sample_rate_hz)?;
    if bytes.len() != required {
        return Err(JsError::new(
            "capture ends before the GPU acquisition window",
        ));
    }
    let mut decoder = RawDecoder::new(format.parse()?, sample_rate_hz, if_hz)?;
    let mut samples = Vec::new();
    decoder.push(bytes, &mut samples)?;
    decoder.finish()?;
    let grid = prepare_acquisition_grid(&samples, sample_rate_hz, browser_search())?;
    Ok(grid.into_iter().flatten().collect())
}

#[wasm_bindgen]
pub fn ca_chips() -> Vec<i32> {
    (1..=32)
        .flat_map(|prn| ca_code(prn).unwrap())
        .map(i32::from)
        .collect()
}

fn browser_fix(gps_week: i32, fix: pseudorange_core::Fix) -> BrowserFix {
    let mut velocity = Vec::new();
    if let Some(value) = fix.velocity_mps {
        velocity.extend(value);
    }
    BrowserFix {
        gps_week,
        tow_seconds: fix.gps_tow_seconds,
        latitude_deg: fix.geodetic.latitude_deg,
        longitude_deg: fix.geodetic.longitude_deg,
        altitude_m: fix.geodetic.height_m,
        clock_bias_m: fix.clock_bias_m,
        ecef: fix.ecef_m,
        velocity,
        iterations: fix
            .iterations
            .into_iter()
            .flat_map(|ecef| {
                let point = pseudorange_core::ecef_to_geodetic(ecef);
                [point.latitude_deg, point.longitude_deg]
            })
            .collect(),
        sky: fix
            .sky_positions
            .into_iter()
            .flat_map(|(prn, azimuth, elevation)| [f64::from(prn), azimuth, elevation])
            .collect(),
        residuals: fix
            .residuals_m
            .into_iter()
            .flat_map(|(prn, residual)| [f64::from(prn), residual])
            .collect(),
    }
}

use pseudorange_core::{BurstFix, BurstReceiver};

/// Offline sparse playback. All offsets exposed to the File API are bytes.
#[wasm_bindgen]
pub struct BrowserBursts {
    rx: BurstReceiver,
    rate: f64,
    format: SampleFormat,
    if_hz: f64,
    total: u64,
    latest: Option<BurstFix>,
}

#[wasm_bindgen]
impl BrowserBursts {
    #[wasm_bindgen(constructor)]
    pub fn new(
        format: &str,
        rate: f64,
        if_hz: f64,
        week: i32,
        tow: f64,
        nav: &str,
        file_bytes: f64,
    ) -> Result<Self, JsError> {
        let format: SampleFormat = format.parse()?;
        let width = format.frame_bytes() as f64;
        if !file_bytes.is_finite() || file_bytes < width || file_bytes % width != 0.0 {
            return Err(JsError::new("Incomplete burst capture"));
        }
        RawDecoder::new(format, rate, if_hz)?;
        let search = AcquisitionConfig {
            periods: 8,
            ..browser_search()
        };
        let rx = BurstReceiver::new(rate, RinexNav::parse(nav)?, week, tow, search, true)?;
        Ok(Self {
            rx,
            rate,
            format,
            if_hz,
            total: (file_bytes / width) as u64,
            latest: None,
        })
    }

    pub fn window_bytes(&self) -> usize {
        (self.rate * 8.0 / 1000.0).ceil() as usize * self.format.frame_bytes()
    }

    pub fn offset_bytes(&self, second: u32) -> f64 {
        (self.rate * f64::from(second)).round() * self.format.frame_bytes() as f64
    }

    pub fn push(&mut self, second: u32, raw: &[u8]) -> Result<bool, JsError> {
        self.latest = None;
        if raw.len() != self.window_bytes() {
            return Err(JsError::new("Expected 8 ms of IQ"));
        }
        let mut samples = Vec::new();
        RawDecoder::new(self.format, self.rate, self.if_hz)?.push(raw, &mut samples)?;
        let offset = (self.rate * f64::from(second)).round() as u64;
        self.latest = self.rx.push(offset, &samples).ok();
        Ok(self.latest.is_some())
    }

    /// Byte count per probe followed by file offsets.
    pub fn clock_plan(&self) -> Vec<f64> {
        let Some((starts, len)) = self.rx.clock_plan(self.total) else {
            return vec![];
        };
        let width = self.format.frame_bytes() as f64;
        std::iter::once(len as f64 * width)
            .chain(starts.iter().map(|&s| s as f64 * width))
            .collect()
    }

    pub fn calibrate(&mut self, raw: &[u8]) -> Vec<f64> {
        let Some(first) = self.latest.as_mut() else {
            return vec![];
        };
        self.rx
            .calibrate(first, self.total, raw, self.format, self.if_hz)
            .map_or_else(Vec::new, |r| {
                let mut values = vec![
                    u8::from(r.accepted) as f64,
                    r.shift_ms as f64,
                    r.score,
                    r.margin,
                ];
                values.extend(
                    r.profile
                        .into_iter()
                        .flat_map(|(shift, value)| [shift as f64, value]),
                );
                values
            })
    }

    pub fn fix(&self) -> Result<BrowserFix, JsError> {
        let sol = self.latest.as_ref().ok_or_else(|| JsError::new("No fix"))?;
        Ok(browser_fix(sol.gps_week, sol.fix.clone()))
    }

    pub fn unanchored(&self) -> Vec<f64> {
        self.latest
            .as_ref()
            .map_or_else(Vec::new, |s| s.free_time_ecef_m.to_vec())
    }
}
