use pseudorange_core::{AcquisitionPeak, TrackingChannel};
use pseudorange_sim::{CaptureConfig, Signal, render};
use std::hint::black_box;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: tracking_speed <sample-rate-Hz> <channel-count>".into());
    }
    let rate: f64 = args[0].parse()?;
    let count: u8 = args[1].parse()?;
    if !matches!(rate, 4_000_000.0 | 8_000_000.0) || !matches!(count, 8 | 12) {
        return Err("expected 4 or 8 Msps and 8 or 12 channels".into());
    }
    let seconds = 1.0;
    let signals: Vec<_> = (1..=count)
        .map(|prn| Signal {
            prn,
            code_delay_chips: 11.81 * f64::from(prn),
            doppler_hz: -2100.0 + f64::from(prn) * 312.0,
            cn0_db_hz: 47.0,
        })
        .collect();
    let samples = render(
        CaptureConfig {
            sample_rate_hz: rate,
            sample_count: (rate * seconds) as usize,
            seed: 19,
        },
        &signals,
    )?;
    let mut epochs = Vec::new();
    let mut elapsed = Vec::new();
    let mut locked = 0;
    let mut tracked = 0;
    for repetition in 0..4 {
        let mut channels = signals
            .iter()
            .map(|signal| {
                TrackingChannel::new(
                    AcquisitionPeak {
                        prn: signal.prn,
                        code_delay_chips: signal.code_delay_chips,
                        doppler_hz: signal.doppler_hz,
                        peak_to_mean: 0.0,
                    },
                    rate,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let begin = Instant::now();
        for chunk in samples.chunks(8192) {
            for channel in &mut channels {
                epochs.clear();
                channel.push(black_box(chunk), &mut epochs);
                if repetition == 3 {
                    tracked += epochs.len();
                    locked += epochs.iter().filter(|epoch| epoch.locked).count();
                }
                black_box(&epochs);
            }
        }
        let seconds = begin.elapsed().as_secs_f64();
        if repetition != 0 {
            elapsed.push(seconds);
        }
    }
    elapsed.sort_by(f64::total_cmp);
    let median = elapsed[1];
    println!(
        "{rate},{count},{seconds:.3},{median:.6},{:.6},{tracked},{locked}",
        seconds / median
    );
    Ok(())
}
