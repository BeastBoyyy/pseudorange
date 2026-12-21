use pseudorange_core::{AcquisitionConfig, acquire};
use pseudorange_sim::{CaptureConfig, Signal, render};

const RATE: f64 = 4_001_201.0;

#[test]
fn fft_search_finds_fractional_phases_on_a_nonintegral_sample_grid() {
    let search = AcquisitionConfig {
        periods: 5,
        max_doppler_hz: 3000,
        doppler_step_hz: 500,
        ..AcquisitionConfig::default()
    };
    let signals = [
        Signal {
            prn: 4,
            code_delay_chips: 71.3,
            doppler_hz: 910.0,
            cn0_db_hz: 48.0,
        },
        Signal {
            prn: 22,
            code_delay_chips: 1022.8,
            doppler_hz: -2160.0,
            cn0_db_hz: 45.0,
        },
    ];
    let samples = render(
        CaptureConfig {
            sample_rate_hz: RATE,
            sample_count: search.required_samples(RATE).unwrap(),
            seed: 71,
        },
        &signals,
    )
    .unwrap();
    let result = acquire(&samples, RATE, &[4, 8, 22], search, Some(4)).unwrap();
    assert_eq!(result.detections.len(), signals.len());
    for signal in signals {
        let peak = result
            .detections
            .iter()
            .find(|peak| peak.prn == signal.prn)
            .unwrap();
        let phase_error =
            (peak.code_delay_chips - signal.code_delay_chips + 511.5).rem_euclid(1023.0) - 511.5;
        assert!(phase_error.abs() < 0.5, "PRN {}: {peak:?}", signal.prn);
        assert!(
            (peak.doppler_hz - signal.doppler_hz).abs() < 250.0,
            "PRN {}: {peak:?}",
            signal.prn
        );
        eprintln!(
            "PRN {}: delay error {phase_error:+.3} chips, Doppler error {:+.0} Hz, score {:.2}",
            signal.prn,
            peak.doppler_hz - signal.doppler_hz,
            peak.peak_to_mean
        );
    }
    let surface = result.surface.unwrap();
    assert_eq!(surface.prn, 4);
    assert_eq!(surface.doppler_hz.len(), 13);
    assert_eq!(surface.normalized_power.len(), surface.delay_bins * 13);
}

#[test]
fn rejects_silence_noise_and_invalid_arguments() {
    let search = AcquisitionConfig {
        periods: 4,
        max_doppler_hz: 2000,
        ..AcquisitionConfig::default()
    };
    let sample_count = search.required_samples(RATE).unwrap();
    assert!(acquire(&[[0.0; 2]; 8], RATE, &[1], search, None).is_err());
    let silent = vec![[0.0; 2]; sample_count];
    assert!(
        acquire(&silent, RATE, &[1], search, None)
            .unwrap()
            .detections
            .is_empty()
    );
    assert!(acquire(&silent, RATE, &[1, 1], search, None).is_err());
    assert!(acquire(&silent, RATE, &[0], search, None).is_err());
    assert!(acquire(&silent, RATE, &[1], search, Some(2)).is_err());
    for seed in 19..22 {
        let noise = render(
            CaptureConfig {
                sample_rate_hz: RATE,
                sample_count,
                seed,
            },
            &[],
        )
        .unwrap();
        assert!(
            acquire(&noise, RATE, &[4, 8, 12, 22], search, None)
                .unwrap()
                .detections
                .is_empty()
        );
    }
}
