use pseudorange_core::RawDecoder;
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
