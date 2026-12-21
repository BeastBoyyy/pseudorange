use crate::{
    BroadcastEphemeris, EphemerisDecoder, Fix, GPS_L1_HZ, GPS_WEEK_SECONDS, Ionosphere, LnavFrame,
    NavigationChannel, Observation, PositionError, RinexNav, TrackingEpoch, decode_ionosphere,
    resolve_gps_week, solve_position,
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
}

impl Navigator {
    pub fn new(sample_rate: f64, reference_week: i32, aid: Option<RinexNav>) -> Self {
        Self {
            sample_rate,
            week: reference_week,
            streams: std::array::from_fn(|_| Stream::default()),
            ionosphere: aid.as_ref().and_then(|nav| nav.ionosphere),
            aid,
        }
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
        Ok((week, solve_position(&observations, self.ionosphere, true)?))
    }
}
