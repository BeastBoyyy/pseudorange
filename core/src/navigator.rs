use crate::{
    BroadcastEphemeris, EphemerisDecoder, Fix, GPS_L1_HZ, GPS_WEEK_SECONDS, Ionosphere, LnavFrame,
    NavigationChannel, Observation, PositionError, RinexNav, TrackingEpoch, checked_position,
    decode_ionosphere, resolve_gps_week,
};

#[derive(Default)]
struct Stream {
    decoder: NavigationChannel,
    ephemeris_decoder: EphemerisDecoder,
    ephemeris: Option<BroadcastEphemeris>,
    latest: Option<TrackingEpoch>,
    anchor: Option<(LnavFrame, u64, i32)>,
}

/// Maintains one LNAV time anchor per channel and interpolates transmit times
/// to a common capture sample. An optional RINEX file supplies ephemerides
/// during captures too short to receive all three orbital subframes.
pub struct Navigator {
    sample_rate: f64,
    week: i32,
    streams: [Stream; 32],
    aid: Option<RinexNav>,
    ionosphere: Option<Ionosphere>,
    use_troposphere: bool,
    monitor: IntegrityMonitor,
}

impl Navigator {
    pub fn new(sample_rate: f64, reference_week: i32, aid: Option<RinexNav>) -> Self {
        Self {
            sample_rate,
            week: reference_week,
            streams: std::array::from_fn(|_| Stream::default()),
            ionosphere: aid.as_ref().and_then(|nav| nav.ionosphere),
            use_troposphere: true,
            monitor: IntegrityMonitor::default(),
            aid,
        }
    }

    pub fn set_troposphere(&mut self, enabled: bool) {
        self.use_troposphere = enabled;
    }

    pub fn push(&mut self, epoch: TrackingEpoch) -> Option<LnavFrame> {
        let stream = self
            .streams
            .get_mut(usize::from(epoch.prn.checked_sub(1)?))?;
        stream.latest = Some(epoch);
        let frame = stream.decoder.push(&epoch)?;
        if frame.id == 1
            && let Some(week) = resolve_gps_week((frame.words[2] >> 14) as u16, self.week)
        {
            self.week = week;
        }
        let anchor_week = stream.anchor.map_or(self.week, |(prior, _, week)| {
            if frame.next_tow_seconds + 300 < prior.next_tow_seconds {
                week + 1
            } else {
                self.week.max(week)
            }
        });
        stream.anchor = Some((frame, epoch.sequence, anchor_week));
        if let Some(ephemeris) = stream.ephemeris_decoder.push(epoch.prn, frame, anchor_week) {
            stream.ephemeris = Some(ephemeris);
        }
        if let Some(ionosphere) = decode_ionosphere(&frame) {
            self.ionosphere = Some(ionosphere);
        }
        Some(frame)
    }

    pub fn fix(&self) -> Result<(i32, Fix), PositionError> {
        let (week, _, observations) = self.observations()?;
        Ok((
            week,
            checked_position(&observations, self.ionosphere, self.use_troposphere)?,
        ))
    }

    pub fn observations(&self) -> Result<(i32, f64, Vec<Observation>), PositionError> {
        if !self.sample_rate.is_finite() || self.sample_rate <= 0.0 {
            return Err(PositionError::InvalidObservation);
        }
        let mut usable = Vec::new();
        for stream in &self.streams {
            let (Some(last), Some((frame, sequence, anchor_week))) = (stream.latest, stream.anchor)
            else {
                continue;
            };
            if !last.locked || last.sequence < sequence || last.sequence - sequence > 20_000 {
                continue;
            }
            let tow = f64::from(frame.next_tow_seconds) + (last.sequence - sequence) as f64 * 0.001;
            let week = anchor_week + (tow / GPS_WEEK_SECONDS).floor() as i32;
            let tow = tow.rem_euclid(GPS_WEEK_SECONDS);
            let ephemeris = stream
                .ephemeris
                .as_ref()
                .filter(|eph| eph.health == 0)
                .or_else(|| self.aid.as_ref()?.ephemeris(last.prn, week, tow));
            if let Some(ephemeris) = ephemeris {
                usable.push((week, last, tow, *ephemeris));
            }
        }
        let common_sample = usable
            .iter()
            .map(|(_, last, _, _)| last.end_sample)
            .reduce(f64::min)
            .ok_or(PositionError::InsufficientSatellites)?;
        let week = usable[0].0;
        let observations: Vec<_> = usable
            .into_iter()
            .map(|(_, last, tow, ephemeris)| {
                let transmit_offset = (common_sample - last.end_sample) / self.sample_rate
                    * (1.0 + last.doppler_hz / GPS_L1_HZ);
                Observation {
                    ephemeris,
                    sv_tow_seconds: tow + transmit_offset,
                    doppler_hz: Some(last.doppler_hz),
                    cn0_db_hz: last.cn0_db_hz,
                }
            })
            .collect();
        Ok((week, common_sample, observations))
    }

    pub fn integrity_scores(
        &mut self,
        secondary_peaks: &[f64],
    ) -> Result<IntegrityScores, PositionError> {
        let (_, sample, observations) = self.observations()?;
        let raw = solve_position(&observations, self.ionosphere, self.use_troposphere)?;
        let seconds = sample / self.sample_rate;
        let clock_bias_m = -SPEED_OF_LIGHT * wrap_week(raw.gps_tow_seconds - seconds);
        let residuals: Vec<_> = raw
            .residuals_m
            .iter()
            .map(|&(_, residual)| residual)
            .collect();
        let strengths: Vec<_> = observations.iter().map(|obs| obs.cn0_db_hz).collect();
        let mut doppler_residuals = Vec::new();
        if let (Some(velocity), Some(drift)) = (raw.velocity_mps, raw.clock_drift_mps) {
            for obs in &observations {
                let Some(doppler_hz) = obs.doppler_hz else {
                    continue;
                };
                let state = obs.ephemeris.state_at(obs.sv_tow_seconds);
                let delta = std::array::from_fn(|axis| state.ecef_m[axis] - raw.ecef_m[axis]);
                let travel = norm(delta) / SPEED_OF_LIGHT;
                let rotated = earth_rotation(state.ecef_m, travel);
                let delta = std::array::from_fn(|axis| rotated[axis] - raw.ecef_m[axis]);
                let range = norm(delta);
                let sat_velocity = earth_rotation(state.velocity_mps, travel);
                let relative = std::array::from_fn(|axis| sat_velocity[axis] - velocity[axis]);
                let model =
                    dot(relative, delta) / range + drift - SPEED_OF_LIGHT * state.clock_drift_sps;
                doppler_residuals.push(doppler_hz + model * GPS_L1_HZ / SPEED_OF_LIGHT);
            }
        }
        Ok(self.monitor.update(IntegrityEpoch {
            time_seconds: seconds,
            clock_bias_m,
            clock_drift_mps: raw.clock_drift_mps.unwrap_or(0.0),
            cn0_db_hz: &strengths,
            range_residuals_m: &residuals,
            doppler_residuals_hz: &doppler_residuals,
            secondary_peak_ratios: secondary_peaks,
        }))
    }
}
use crate::position::{dot, norm};
use crate::{
    IntegrityEpoch, IntegrityMonitor, IntegrityScores, SPEED_OF_LIGHT, earth_rotation,
    solve_position, wrap_week,
};
