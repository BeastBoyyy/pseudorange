use std::f64::consts::TAU;
use std::fmt;
use std::str::FromStr;

/// One baseband sample in [in-phase, quadrature] order.
pub type Sample = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    IqI8,
    IqI16,
    IqF32,
    RealI8,
    RealI16,
    RealF32,
}

impl SampleFormat {
    /// Number of bytes in one complete input frame.
    pub fn frame_bytes(self) -> usize {
        match self {
            Self::RealI8 => 1,
            Self::IqI8 | Self::RealI16 => 2,
            Self::IqI16 | Self::RealF32 => 4,
            Self::IqF32 => 8,
        }
    }

    fn unpack(self, bytes: &[u8]) -> Sample {
        let i8_at = |offset| (bytes[offset] as i8) as f32 / 128.0;
        let i16_at = |offset| {
            i16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap()) as f32 / 32768.0
        };
        let f32_at = |offset| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());

        match self {
            Self::IqI8 => [i8_at(0), i8_at(1)],
            Self::IqI16 => [i16_at(0), i16_at(2)],
            Self::IqF32 => [f32_at(0), f32_at(4)],
            Self::RealI8 => [i8_at(0), 0.0],
            Self::RealI16 => [i16_at(0), 0.0],
            Self::RealF32 => [f32_at(0), 0.0],
        }
    }
}

impl FromStr for SampleFormat {
    type Err = SampleError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "iq-i8" => Ok(Self::IqI8),
            "iq-i16" => Ok(Self::IqI16),
            "iq-f32" => Ok(Self::IqF32),
            "real-i8" => Ok(Self::RealI8),
            "real-i16" => Ok(Self::RealI16),
            "real-f32" => Ok(Self::RealF32),
            _ => Err(SampleError::UnknownFormat),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleError {
    UnknownFormat,
    InvalidRate,
    InvalidIf,
    IncompleteFrame { bytes: usize },
    NonFiniteSample,
}

impl fmt::Display for SampleError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => write!(out, "unknown raw sample format"),
            Self::InvalidRate => write!(out, "sample rate must be positive and finite"),
            Self::InvalidIf => write!(
                out,
                "IF must be finite and strictly inside the Nyquist band"
            ),
            Self::IncompleteFrame { bytes } => {
                write!(
                    out,
                    "capture ends with {bytes} byte(s) of an incomplete sample"
                )
            }
            Self::NonFiniteSample => write!(out, "encountered a non-finite sample"),
        }
    }
}

impl std::error::Error for SampleError {}

/// Incremental decoder for headerless, little-endian samples.
///
/// A nonzero IF applies exp(-j*2*pi*IF*t). Real input is zero-extended to complex
/// before mixing. Channel filtering and resampling belong downstream.
pub struct RawDecoder {
    format: SampleFormat,
    phase_cycles: f64,
    cycles_per_sample: f64,
    tail: [u8; 8],
    tail_len: usize,
}

impl RawDecoder {
    pub fn new(format: SampleFormat, sample_rate_hz: f64, if_hz: f64) -> Result<Self, SampleError> {
        if !sample_rate_hz.is_finite() || sample_rate_hz <= 0.0 {
            return Err(SampleError::InvalidRate);
        }
        let cycles_per_sample = -if_hz / sample_rate_hz;
        if !cycles_per_sample.is_finite() || cycles_per_sample.abs() >= 0.5 {
            return Err(SampleError::InvalidIf);
        }
        Ok(Self {
            format,
            phase_cycles: 0.0,
            cycles_per_sample,
            tail: [0; 8],
            tail_len: 0,
        })
    }

    /// Append complete samples to output and retain any trailing frame bytes.
    /// A sample error ends decoding. Discard the decoder and partial output.
    pub fn push(&mut self, mut input: &[u8], output: &mut Vec<Sample>) -> Result<(), SampleError> {
        let width = self.format.frame_bytes();
        if self.tail_len != 0 {
            let copied = input.len().min(width - self.tail_len);
            let end = self.tail_len + copied;
            self.tail[self.tail_len..end].copy_from_slice(&input[..copied]);
            self.tail_len = end;
            if end != width {
                return Ok(());
            }
            let sample = self.format.unpack(&self.tail[..width]);
            output.push(self.mix(sample)?);
            input = &input[copied..];
        }

        let frames = input.chunks_exact(width);
        let remainder = frames.remainder();
        output.reserve(frames.len());
        for frame in frames {
            output.push(self.mix(self.format.unpack(frame))?);
        }
        self.tail[..remainder.len()].copy_from_slice(remainder);
        self.tail_len = remainder.len();
        Ok(())
    }

    /// Check that the caller supplied a whole number of frames.
    pub fn finish(&self) -> Result<(), SampleError> {
        if self.tail_len != 0 {
            return Err(SampleError::IncompleteFrame {
                bytes: self.tail_len,
            });
        }
        Ok(())
    }

    fn mix(&mut self, mut sample: Sample) -> Result<Sample, SampleError> {
        if self.cycles_per_sample != 0.0 {
            let (sin, cos) = (TAU * self.phase_cycles).sin_cos();
            let [i, q] = sample.map(f64::from);
            sample = [(i * cos - q * sin) as f32, (q * cos + i * sin) as f32];
            self.phase_cycles += self.cycles_per_sample;
            self.phase_cycles -= self.phase_cycles.round();
        }
        if !sample[0].is_finite() || !sample[1].is_finite() {
            return Err(SampleError::NonFiniteSample);
        }
        Ok(sample)
    }
}
