use pseudorange_core::{
    AcquisitionConfig, IntegrityEpoch, IntegrityMonitor, RawDecoder, Sample, SampleFormat, acquire,
};
use std::error::Error;
use std::path::PathBuf;

const RATE: f64 = 25_000_000.0;

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("provide TEXBAT window folder")?,
    );
    let config = AcquisitionConfig {
        max_doppler_hz: 6500,
        ..AcquisitionConfig::default()
    };
    let reference = load(&root.join("cleanStatic-60s.iq"))?;
    let initial = acquire(
        &reference,
        RATE,
        &(1..=32).collect::<Vec<_>>(),
        config,
        None,
    )?;
    let prns: Vec<_> = initial
        .detections
        .iter()
        .take(4)
        .map(|peak| peak.prn)
        .collect();
    if prns.is_empty() {
        return Err("no clean channels acquired for TEXBAT shape comparison".into());
    }
    println!("capture,offset_seconds,nominal_label,channels,max_secondary_ratio,shape_score");
    for capture in ["cleanStatic", "ds3"] {
        for seconds in [60, 170, 200, 240] {
            let samples = load(&root.join(format!("{capture}-{seconds}s.iq")))?;
            let mut ratios = Vec::new();
            for &prn in &prns {
                let result = acquire(&samples, RATE, &[prn], config, Some(prn))?;
                let surface = result.surface.unwrap();
                let bins = surface.delay_bins;
                let best = surface
                    .normalized_power
                    .iter()
                    .enumerate()
                    .max_by(|(_, left), (_, right)| left.total_cmp(right));
                if let Some((index, &primary)) = best
                    && primary >= result.threshold as f32
                {
                    let row = &surface.normalized_power[index / bins * bins..][..bins];
                    let phase = index % bins;
                    let secondary = (6..=20)
                        .flat_map(|offset| {
                            [
                                row[(phase + offset) % bins],
                                row[(phase + bins - offset) % bins],
                            ]
                        })
                        .fold(0.0, f32::max);
                    ratios.push(f64::from(secondary / primary));
                }
            }
            let result = IntegrityMonitor::default().update(IntegrityEpoch {
                time_seconds: f64::from(seconds),
                clock_bias_m: 0.0,
                clock_drift_mps: 0.0,
                cn0_db_hz: &[],
                range_residuals_m: &[],
                doppler_residuals_hz: &[],
                secondary_peak_ratios: &ratios,
            });
            let label = if capture == "ds3" && seconds > 110 {
                "post_onset"
            } else {
                "clean"
            };
            let max_ratio = ratios.iter().copied().fold(0.0, f64::max);
            println!(
                "{capture},{seconds},{label},{},{max_ratio:.6},{:.6}",
                ratios.len(),
                result.peak_shape
            );
        }
    }
    Ok(())
}

fn load(path: &std::path::Path) -> Result<Vec<Sample>, Box<dyn Error>> {
    let bytes = std::fs::read(path)?;
    let mut decoder = RawDecoder::new(SampleFormat::IqI16, RATE, 0.0)?;
    let mut samples = Vec::new();
    decoder.push(&bytes, &mut samples)?;
    decoder.finish()?;
    Ok(samples)
}
