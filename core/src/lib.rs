//! File-independent GPS receiver components.

mod ca_code;
mod samples;

pub use ca_code::{CA_CODE_LENGTH, CaCode, ca_code};
pub use samples::{RawDecoder, Sample, SampleError, SampleFormat};
