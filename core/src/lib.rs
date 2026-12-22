//! File-independent GPS receiver components.

mod acquisition;
mod burst;
mod ca_code;
mod ephemeris;
mod fft;
mod integrity;
mod lnav;
mod navigator;
mod orbit;
mod position;
mod receiver;
mod rinex;
mod samples;
mod snapshot;
mod tracking;

pub use ca_code::{CA_CODE_LENGTH, CaCode, ca_code};
pub use samples::{RawDecoder, Sample, SampleError, SampleFormat};

pub use acquisition::reduce_acquisition_grid;
pub use acquisition::{
    AcquisitionConfig, AcquisitionError, AcquisitionPeak, AcquisitionResult, AcquisitionSurface,
    acquire, detection_threshold, prepare_acquisition_grid,
};
pub use burst::{BurstFix, BurstReceiver, ClockCadence, ClockReport};
pub use ephemeris::{Almanac, EphemerisDecoder, decode_almanac, decode_ionosphere};
pub use integrity::{IntegrityEpoch, IntegrityMonitor, IntegrityScores, checked_position};
pub use lnav::{
    BitSynchronizer, LnavDecoder, LnavFrame, NavigationChannel, TimedBit, decode_lnav_word,
    encode_lnav_word, resolve_gps_week,
};
pub use navigator::Navigator;
pub use orbit::{
    BroadcastEphemeris, EARTH_ROTATION_RATE, GPS_L1_HZ, GPS_WEEK_SECONDS, Ionosphere,
    SPEED_OF_LIGHT, SatelliteState, wrap_week,
};
pub use position::{
    Fix, Geodetic, Observation, PositionError, atmospheric_delay, earth_rotation, ecef_to_geodetic,
    solve_position,
};
pub use receiver::{Receiver, ReceiverError};
pub use rinex::{RinexError, RinexNav};
pub use snapshot::{SnapshotError, SnapshotFix, snapshot_position};
pub use tracking::{InvalidTrackingSeed, TrackingChannel, TrackingEpoch};
