use pseudorange_core::{AcquisitionConfig, Receiver};
use pseudorange_sim::{CaptureConfig, Signal, render};

const RATE: f64 = 4_000_000.0;
const DELAY: f64 = 132.25;
const DOPPLER: f64 = 1380.0;

fn nav_bit(number: u64) -> bool {
    number.wrapping_mul(0x9e3779b97f4a7c15).count_ones() % 2 == 1
}

#[test]
fn tracks_weak_signal_and_preserves_data_polarity() {
    for (cn0, seed) in [(35.0, 4325), (45.0, 6254)] {
        let duration = 2.0;
        let mut samples = render(
            CaptureConfig {
                sample_rate_hz: RATE,
                sample_count: (RATE * duration) as usize,
                seed,
            },
            &[Signal {
                prn: 27,
                code_delay_chips: DELAY,
                doppler_hz: DOPPLER,
                cn0_db_hz: cn0,
            }],
        )
        .unwrap();
        let delay_samples = DELAY * RATE / 1_023_000.0;
        let samples_per_bit = RATE * 0.020;
        for (index, sample) in samples.iter_mut().enumerate() {
            let bit_number = ((index as f64 - delay_samples) / samples_per_bit).floor() as i64;
            if nav_bit(bit_number as u64) {
                sample[0] = -sample[0];
                sample[1] = -sample[1];
            }
        }

        let config = AcquisitionConfig {
            periods: 20,
            max_doppler_hz: 2500,
            doppler_step_hz: 250,
            ..AcquisitionConfig::default()
        };
        let mut receiver = Receiver::new(RATE, config, vec![27], None).unwrap();
        let mut epochs = Vec::new();
        for chunk in samples.chunks(8131) {
            receiver.push(chunk, &mut epochs).unwrap();
        }
        assert_eq!(receiver.acquisition().unwrap().detections.len(), 1);

        assert!((1998..=2000).contains(&epochs.len()));
        let settled = &epochs[500..];
        let unlocked = settled.iter().filter(|epoch| !epoch.locked).count();
        let cn0_error =
            (settled.iter().map(|epoch| epoch.cn0_db_hz).sum::<f64>() / settled.len() as f64) - cn0;
        let average_hz =
            settled.iter().map(|epoch| epoch.doppler_hz).sum::<f64>() / settled.len() as f64;
        eprintln!(
            "{cn0} dB-Hz: {unlocked} unlocked epochs, mean C/N0 error {cn0_error:+.2} dB, mean Doppler {average_hz:.2} Hz"
        );
        assert_eq!(unlocked, 0);
        assert!(cn0_error.abs() < 2.0);
        assert!((average_hz - DOPPLER).abs() < 3.0);

        if cn0 >= 45.0 {
            let mut decisions = Vec::new();
            for bit in 30..99 {
                let start = delay_samples + bit as f64 * samples_per_bit;
                let end = start + samples_per_bit;
                let sum: f32 = settled
                    .iter()
                    .filter(|epoch| {
                        let mid = epoch.end_sample - RATE * 0.0005;
                        (start..end).contains(&mid)
                    })
                    .map(|epoch| epoch.prompt[0])
                    .sum();
                decisions.push((sum < 0.0) ^ nav_bit(bit));
            }
            let expected_polarity = decisions[0];
            let errors = decisions
                .iter()
                .filter(|&&polarity| polarity != expected_polarity)
                .count();
            eprintln!("{cn0} dB-Hz: {errors} errors in {} bits", decisions.len());
            assert_eq!(errors, 0);
        }
    }
}
