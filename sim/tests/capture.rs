use pseudorange_core::{CA_CODE_LENGTH, RawDecoder, Sample, SampleFormat, ca_code};
use pseudorange_sim::{CaptureConfig, Signal, render, write_iq_f32};
use std::f64::consts::TAU;

const RATE: f64 = 2_046_000.0;
const SAMPLES_PER_PERIOD: usize = 2046;

#[test]
fn recovers_known_signals_from_a_raw_file_with_direct_correlation() {
    let signals = [
        Signal {
            prn: 4,
            code_delay_chips: 71.0,
            doppler_hz: 1_000.0,
            cn0_db_hz: 52.0,
        },
        Signal {
            prn: 22,
            code_delay_chips: 991.0,
            doppler_hz: -2_000.0,
            cn0_db_hz: 50.0,
        },
    ];
    let generated = render(
        CaptureConfig {
            sample_rate_hz: RATE,
            sample_count: SAMPLES_PER_PERIOD,
            seed: 17,
        },
        &signals,
    )
    .unwrap();

    let path = std::env::temp_dir().join(format!("pseudorange-fixture-{}.iq", std::process::id()));
    {
        let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        write_iq_f32(&mut output, &generated).unwrap();
        std::io::Write::flush(&mut output).unwrap();
    }
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let mut decoder = RawDecoder::new(SampleFormat::IqF32, RATE, 0.0).unwrap();
    let mut samples = Vec::new();
    for bytes in bytes.chunks(997) {
        decoder.push(bytes, &mut samples).unwrap();
    }
    decoder.finish().unwrap();
    assert_eq!(samples, generated);

    for signal in signals {
        let code = ca_code(signal.prn).unwrap();
        let mut peak = (0.0, 0, 0);
        for doppler_hz in (-3000..=3000).step_by(1000) {
            let wiped: Vec<_> = samples
                .iter()
                .enumerate()
                .map(|(index, &[i, q])| {
                    let (sin, cos) = (-TAU * f64::from(doppler_hz) * index as f64 / RATE).sin_cos();
                    [
                        f64::from(i) * cos - f64::from(q) * sin,
                        f64::from(q) * cos + f64::from(i) * sin,
                    ]
                })
                .collect();

            for delay in 0..CA_CODE_LENGTH {
                let mut i = 0.0;
                let mut q = 0.0;
                for (index, &[real, imag]) in wiped.iter().enumerate() {
                    let chip =
                        f64::from(code[(index / 2 + CA_CODE_LENGTH - delay) % CA_CODE_LENGTH]);
                    i += real * chip;
                    q += imag * chip;
                }
                let power = i * i + q * q;
                if power > peak.0 {
                    peak = (power, delay, doppler_hz);
                }
            }
        }
        assert_eq!(peak.1 as f64, signal.code_delay_chips, "PRN {}", signal.prn);
        assert_eq!(f64::from(peak.2), signal.doppler_hz, "PRN {}", signal.prn);
        eprintln!("PRN {}: {} chips, {} Hz", signal.prn, peak.1, peak.2);
    }
}

#[test]
fn renders_repeatable_noise_and_rejects_invalid_configuration() {
    let config = CaptureConfig {
        sample_rate_hz: RATE,
        sample_count: 32,
        seed: 0,
    };
    let noise = render(config, &[]).unwrap();
    assert_eq!(noise.len(), 32);
    assert_eq!(noise, render(config, &[]).unwrap());
    assert_ne!(
        noise,
        render(CaptureConfig { seed: 1, ..config }, &[]).unwrap()
    );
    assert!(noise.iter().any(|sample| *sample != Sample::default()));
    assert!(
        render(
            CaptureConfig {
                sample_rate_hz: f64::NAN,
                ..config
            },
            &[]
        )
        .is_err()
    );

    let invalid = Signal {
        prn: 0,
        code_delay_chips: 0.0,
        doppler_hz: 0.0,
        cn0_db_hz: 45.0,
    };
    assert!(render(config, &[invalid]).is_err());
}
