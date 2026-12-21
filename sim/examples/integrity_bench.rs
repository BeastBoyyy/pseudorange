use pseudorange_core::{IntegrityEpoch, IntegrityMonitor};
use std::error::Error;

const CASES: [&str; 3] = [
    "clock_discontinuity",
    "range_and_doppler_fault",
    "secondary_peak_overlap",
];
const ONSET: usize = 30;
const EPOCHS: usize = 90;
const RUNS: usize = 64;

fn main() -> Result<(), Box<dyn Error>> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "roc".into());
    let clean: Vec<_> = (0..RUNS)
        .flat_map(|trial| simulation(None, trial))
        .collect();
    if mode == "roc" {
        println!("scenario,threshold,false_alarm_rate,detection_rate");
        for (id, scenario) in CASES.iter().enumerate() {
            let changed: Vec<_> = (0..RUNS)
                .flat_map(|trial| simulation(Some(id), trial).into_iter().skip(ONSET))
                .collect();
            for step in 0..=100 {
                let threshold = f64::from(step) / 40.0;
                let false_alarms = clean.iter().filter(|&&score| score >= threshold).count();
                let hits = changed.iter().filter(|&&score| score >= threshold).count();
                println!(
                    "{scenario},{threshold:.3},{:.6},{:.6}",
                    false_alarms as f64 / clean.len() as f64,
                    hits as f64 / changed.len() as f64
                );
            }
        }
    } else if mode == "delay" {
        println!("scenario,trial,delay_s,detected");
        for (id, scenario) in CASES.iter().enumerate() {
            for trial in 0..RUNS {
                let scores = simulation(Some(id), trial);
                match scores[ONSET..].iter().position(|&score| score >= 1.0) {
                    Some(delay) => println!("{scenario},{trial},{:.2},true", delay as f64 * 0.2),
                    None => println!("{scenario},{trial},,false"),
                }
            }
        }
    } else {
        return Err("expected roc or delay".into());
    }

    Ok(())
}

fn simulation(case: Option<usize>, trial: usize) -> Vec<f64> {
    let mut seed = trial as u64 + 1;
    let mut random = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 32) as f64 / f64::from(u32::MAX)) * 2.0 - 1.0
    };
    let strength = [35.0, 40.0, 43.0, 45.0, 47.0, 49.0];
    let drift = random() * 1.5;
    let speed = 0.45 + (1.0 + random()) * 0.7;
    let mut monitor = IntegrityMonitor::default();
    let mut scores = Vec::with_capacity(EPOCHS);
    for epoch in 0..EPOCHS {
        let t = epoch as f64 * 0.2;
        let since = epoch.saturating_sub(ONSET) as f64 * 0.2;
        let mut bias = drift * t + random() * 4.0;
        let mut cn0 = strength.map(|value| value + 1.3 * random());
        let mut range = std::array::from_fn::<_, 6, _>(|_| 8.0 * random());
        let mut doppler = std::array::from_fn::<_, 6, _>(|_| 7.0 * random());
        let mut secondary = [0.28 + 0.2 * random(), 0.24 + 0.22 * random()];
        if epoch >= ONSET {
            match case {
                Some(0) => {
                    // Test feature logs at the receiver interface.
                    bias += (21.0 + 30.0 * speed) * (since * 4.0).min(1.0);
                }
                Some(1) => {
                    range[trial % range.len()] += (6.0 + 9.5 * since * speed).min(90.0);
                    doppler[(trial + 2) % doppler.len()] += (4.0 + 5.0 * since * speed).min(45.0);
                }
                Some(2) => {
                    let displacement = (since / (2.0 * speed)).min(1.0);
                    secondary[0] = (0.35 + 0.59 * displacement + 0.09 * random()).clamp(0.0, 1.0);
                    for (index, value) in cn0.iter_mut().enumerate() {
                        *value = strength[index] * (1.0 - displacement)
                            + (45.6 + 0.35 * random()) * displacement;
                    }
                }
                _ => {}
            }
        }
        let score = monitor.update(IntegrityEpoch {
            time_seconds: t,
            clock_bias_m: bias,
            clock_drift_mps: drift,
            cn0_db_hz: &cn0,
            range_residuals_m: &range,
            doppler_residuals_hz: &doppler,
            secondary_peak_ratios: &secondary,
        });
        scores.push(score.maximum());
    }
    scores
}
