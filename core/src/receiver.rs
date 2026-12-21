use crate::{
    AcquisitionConfig, AcquisitionError, AcquisitionResult, InvalidTrackingSeed, Sample,
    TrackingChannel, TrackingEpoch, acquire,
};
use std::fmt;

/// Chunk-fed receiver. Buffers only the initial acquisition window and the
/// accumulated state of each tracked channel.
pub struct Receiver {
    rate: f64,
    settings: AcquisitionConfig,
    prns: Vec<u8>,
    surface_prn: Option<u8>,
    required_samples: usize,
    initial_samples: Vec<Sample>,
    acquisition: Option<AcquisitionResult>,
    channels: Vec<TrackingChannel>,
}

#[derive(Debug)]
pub enum ReceiverError {
    Acquisition(AcquisitionError),
    Tracking(InvalidTrackingSeed),
    AlreadyInitialized,
}

impl fmt::Display for ReceiverError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Acquisition(error) => error.fmt(out),
            Self::Tracking(error) => error.fmt(out),
            Self::AlreadyInitialized => write!(out, "receiver already has input"),
        }
    }
}

impl std::error::Error for ReceiverError {}

impl Receiver {
    pub fn new(
        rate: f64,
        settings: AcquisitionConfig,
        prns: Vec<u8>,
        surface_prn: Option<u8>,
    ) -> Result<Self, AcquisitionError> {
        let required_samples = settings.required_samples(rate)?;
        Ok(Self {
            rate,
            settings,
            prns,
            surface_prn,
            required_samples,
            initial_samples: Vec::with_capacity(required_samples),
            acquisition: None,
            channels: Vec::new(),
        })
    }

    pub fn acquisition(&self) -> Option<&AcquisitionResult> {
        self.acquisition.as_ref()
    }

    /// Supply external acquisition peaks before streaming sample zero.
    pub fn seed(&mut self, result: AcquisitionResult) -> Result<(), ReceiverError> {
        if self.acquisition.is_some() || !self.initial_samples.is_empty() {
            return Err(ReceiverError::AlreadyInitialized);
        }
        self.install(result)
    }

    fn install(&mut self, result: AcquisitionResult) -> Result<(), ReceiverError> {
        self.channels = result
            .detections
            .iter()
            .map(|&peak| TrackingChannel::new(peak, self.rate))
            .collect::<Result<_, _>>()
            .map_err(ReceiverError::Tracking)?;
        self.acquisition = Some(result);
        Ok(())
    }

    /// Append epochs in channel order within each chunk. Acquisition runs once
    /// at the start. The original acquisition samples feed the tracking loops.
    pub fn push(
        &mut self,
        mut samples: &[Sample],
        output: &mut Vec<TrackingEpoch>,
    ) -> Result<(), ReceiverError> {
        if self.acquisition.is_none() {
            let prefix = samples
                .len()
                .min(self.required_samples - self.initial_samples.len());
            self.initial_samples.extend_from_slice(&samples[..prefix]);
            if self.initial_samples.len() < self.required_samples {
                return Ok(());
            }
            samples = &samples[prefix..];
            let acquisition = acquire(
                &self.initial_samples,
                self.rate,
                &self.prns,
                self.settings,
                self.surface_prn,
            )
            .map_err(ReceiverError::Acquisition)?;
            self.install(acquisition)?;
            let initial = std::mem::take(&mut self.initial_samples);
            for channel in &mut self.channels {
                channel.push(&initial, output);
            }
        }
        for channel in &mut self.channels {
            channel.push(samples, output);
        }
        Ok(())
    }
}
