//! File-independent GPS receiver components.

mod acquisition;
mod ca_code;
mod fft;
mod receiver;
mod samples;
mod tracking;

pub use ca_code::{CA_CODE_LENGTH, CaCode, ca_code};
pub use samples::{RawDecoder, Sample, SampleError, SampleFormat};

pub use acquisition::{
    AcquisitionConfig, AcquisitionError, AcquisitionPeak, AcquisitionResult, AcquisitionSurface,
    acquire,
};
pub use receiver::{Receiver, ReceiverError};
pub use tracking::{InvalidTrackingSeed, TrackingChannel, TrackingEpoch};
