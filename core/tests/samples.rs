use pseudorange_core::{RawDecoder, Sample, SampleError, SampleFormat};

const RATE: f64 = 4_000_000.0;

#[test]
fn decodes_all_six_little_endian_formats_across_odd_chunks() {
    let fixtures: [(SampleFormat, &[u8], &[Sample]); 6] = [
        (
            SampleFormat::IqI8,
            &[128, 64, 32, 192],
            &[[-1.0, 0.5], [0.25, -0.5]],
        ),
        (
            SampleFormat::IqI16,
            &[0, 128, 0, 64, 0, 32, 0, 192],
            &[[-1.0, 0.5], [0.25, -0.5]],
        ),
        (
            SampleFormat::IqF32,
            &[0, 0, 128, 191, 0, 0, 0, 63],
            &[[-1.0, 0.5]],
        ),
        (SampleFormat::RealI8, &[128, 64], &[[-1.0, 0.0], [0.5, 0.0]]),
        (
            SampleFormat::RealI16,
            &[0, 128, 0, 64],
            &[[-1.0, 0.0], [0.5, 0.0]],
        ),
        (SampleFormat::RealF32, &[0, 0, 128, 191], &[[-1.0, 0.0]]),
    ];

    for (format, input, reference) in fixtures {
        for chunk_size in 1..=input.len() {
            let mut decoder = RawDecoder::new(format, RATE, 0.0).unwrap();
            let mut output = Vec::new();
            for chunk in input.chunks(chunk_size) {
                decoder.push(chunk, &mut output).unwrap();
            }
            assert_eq!(decoder.finish(), Ok(()));
            assert_eq!(output, reference, "{format:?}, chunk size {chunk_size}");
        }
    }
}

#[test]
fn mixes_real_if_continuously_across_chunk_boundaries() {
    let mut decoder = RawDecoder::new(SampleFormat::RealI8, RATE, RATE / 4.0).unwrap();
    let mut output = Vec::new();
    decoder.push(&[64], &mut output).unwrap();
    decoder.push(&[0, 192, 0, 64], &mut output).unwrap();
    for (actual, expected) in
        output
            .iter()
            .zip([[0.5, 0.0], [0.0, 0.0], [0.5, 0.0], [0.0, 0.0], [0.5, 0.0]])
    {
        assert!((actual[0] - expected[0]).abs() < 1e-6);
        assert!((actual[1] - expected[1]).abs() < 1e-6);
    }
    assert_eq!(output.len(), 5);
}

#[test]
fn mixes_complex_if_with_either_frequency_sign() {
    for (if_hz, quadrature) in [(RATE / 4.0, 64), (-RATE / 4.0, 192)] {
        let mut decoder = RawDecoder::new(SampleFormat::IqI8, RATE, if_hz).unwrap();
        let mut output = Vec::new();
        decoder
            .push(&[64, 0, 0, quadrature, 192, 0], &mut output)
            .unwrap();
        assert_eq!(output.len(), 3);
        assert!(
            output
                .iter()
                .all(|[i, q]| (*i - 0.5).abs() < 1e-6 && q.abs() < 1e-6)
        );
    }
}

#[test]
fn rejects_invalid_metadata_and_malformed_samples() {
    for rate in [0.0, -RATE, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            RawDecoder::new(SampleFormat::RealI8, rate, 0.0),
            Err(SampleError::InvalidRate)
        ));
    }
    for if_hz in [f64::NAN, f64::INFINITY, RATE, RATE / 2.0] {
        assert!(matches!(
            RawDecoder::new(SampleFormat::RealI8, RATE, if_hz),
            Err(SampleError::InvalidIf)
        ));
    }
    let mut decoder = RawDecoder::new(SampleFormat::IqF32, RATE, 0.0).unwrap();
    let mut output = Vec::new();
    decoder.push(&[0; 7], &mut output).unwrap();
    assert_eq!(
        decoder.finish(),
        Err(SampleError::IncompleteFrame { bytes: 7 })
    );

    let mut decoder = RawDecoder::new(SampleFormat::RealF32, RATE, 0.0).unwrap();
    assert_eq!(
        decoder.push(&f32::NAN.to_le_bytes(), &mut output),
        Err(SampleError::NonFiniteSample)
    );
    assert!(output.is_empty());
}
