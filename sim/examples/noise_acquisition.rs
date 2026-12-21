use pseudorange_core::{AcquisitionConfig, acquire};
use pseudorange_sim::{CaptureConfig, render};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let trials: u32 = std::env::args()
        .nth(1)
        .map_or(Ok(32), |value| value.parse())?;
    if trials == 0 {
        return Err("trial count must be positive".into());
    }

    let sample_rate = 4_000_000.0;
    let search = AcquisitionConfig::default();
    let prns: Vec<_> = (1..=32).collect();
    let mut any_detection = 0;
    let mut total_detections = 0;
    let mut threshold = 0.0;
    for seed in 0..trials {
        let samples = render(
            CaptureConfig {
                sample_rate_hz: sample_rate,
                sample_count: search.required_samples(sample_rate)?,
                seed: u64::from(seed),
            },
            &[],
        )?;
        let result = acquire(&samples, sample_rate, &prns, search, None)?;
        any_detection += usize::from(!result.detections.is_empty());
        total_detections += result.detections.len();
        threshold = result.threshold;
    }
    println!(
        "sample_rate_hz,periods,doppler_max_hz,doppler_step_hz,prns,threshold,trials,files_with_false_alarm,total_detections,observed_file_false_alarm_rate"
    );
    println!(
        "{sample_rate},{},{},{},{},{threshold:.6},{trials},{any_detection},{total_detections},{:.6}",
        search.periods,
        search.max_doppler_hz,
        search.doppler_step_hz,
        prns.len(),
        any_detection as f64 / f64::from(trials)
    );
    Ok(())
}
