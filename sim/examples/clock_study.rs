//! Paired random-access clock experiment. Truth is used only after estimation.
use pseudorange_core::{
    AcquisitionConfig, BurstReceiver, ClockCadence, RawDecoder, RinexNav, SampleFormat,
};
use std::error::Error;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const RATE: f64 = 4_000_000.0;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        return Err("usage: clock_study recorded|motion|static|tokyo|sydney capture nav".into());
    }
    let case = args[0].as_str();
    let (format, week, tow, reference, start, velocity) = match case {
        "recorded" => (
            SampleFormat::IqI16,
            2203,
            41542.2,
            41542.21475090219,
            [4840402.0, -312932.0, 4128949.0],
            [0.0; 3],
        ),
        "motion" => (
            SampleFormat::IqF32,
            2203,
            41548.0,
            41548.0,
            [4840402.0, -312932.0, 4128949.0],
            [17.0, -22.0, 5.0],
        ),
        "static" => (
            SampleFormat::IqI8,
            2190,
            518428.0,
            518428.0,
            [6378137.0, 0.0, 0.0],
            [0.0; 3],
        ),
        "tokyo" => (
            SampleFormat::IqI8,
            2190,
            527400.0,
            527400.0,
            [-3959341.1, 3350643.6, 3699437.8],
            [0.0; 3],
        ),
        "sydney" => (
            SampleFormat::IqI8,
            2190,
            565200.0,
            565200.0,
            [-4646595.5, 2553431.5, -3533589.7],
            [0.0; 3],
        ),
        _ => return Err("unknown dataset".into()),
    };
    let width = format.frame_bytes();
    let mut file = File::open(&args[1])?;
    let total = file.metadata()?.len() / width as u64;
    let nav = RinexNav::parse(&std::fs::read_to_string(&args[2])?)?;
    let search = AcquisitionConfig {
        periods: 8,
        doppler_step_hz: 250,
        ..Default::default()
    };
    let mut bytes = vec![0; search.required_samples(RATE)? * width];
    println!(
        "dataset,start_s,aid_offset_s,plan,decision,free_error_m,result_error_m,free_time_ms,result_time_ms,score,margin,shift_ms,tied_maxima,local_margin,candidate_time_ms"
    );
    for trial in 0..16 {
        let sample = 692012 + trial * 2044436;
        let seconds = sample as f64 / RATE;
        let error = |xyz: [f64; 3]| {
            (0..3)
                .map(|i| (xyz[i] - start[i] - velocity[i] * seconds).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        let time_error = |t: f64| 1000.0 * (t - reference - seconds);
        let offset = [-0.537, -0.0985, 0.113, 0.7295][trial as usize % 4];
        let mut receiver = BurstReceiver::new(
            RATE,
            nav.clone(),
            week,
            tow + offset,
            search,
            matches!(case, "motion" | "recorded"),
        )?;
        file.seek(SeekFrom::Start(sample * width as u64))?;
        file.read_exact(&mut bytes)?;
        let mut samples = Vec::new();
        RawDecoder::new(format, RATE, 0.0)?.push(&bytes, &mut samples)?;
        let initial = receiver.push(sample, &samples);
        for (plan, cadence) in [
            ("staggered", ClockCadence::Staggered),
            ("synchronous", ClockCadence::Synchronous),
            ("permuted", ClockCadence::Staggered),
        ] {
            print!("{case},{seconds:.6},{offset},{plan},");
            let Ok(mut first) = initial.clone() else {
                println!("no_fix,,,,,,,,,,");
                continue;
            };
            let mut rx = receiver.clone();
            rx.set_clock_cadence(cadence);
            let Some((starts, frames)) = rx.clock_plan(total) else {
                println!("too_short,,,,,,,,,,");
                continue;
            };
            let stride = frames * width;
            let mut probes = vec![0; starts.len() * stride];
            for (k, out) in probes.chunks_exact_mut(stride).enumerate() {
                let idx = if plan == "permuted" {
                    (k * 37 + 13) % starts.len()
                } else {
                    k
                };
                file.seek(SeekFrom::Start(starts[idx] * width as u64))?;
                file.read_exact(out)?;
            }
            let pre = first.fix.gps_tow_seconds;
            let report = rx
                .calibrate(&mut first, total, &probes, format, 0.0)
                .ok_or("missing clock evidence")?;
            let ties = report
                .profile
                .iter()
                .filter(|(_, v)| (v - report.score).abs() < 1e-10)
                .count();
            let next = report
                .profile
                .iter()
                .filter(|(s, _)| *s != report.shift_ms)
                .map(|(_, v)| *v)
                .max_by(f64::total_cmp)
                .unwrap();
            let local = report.score - next;
            let candidate = report
                .candidate_tow_seconds
                .map_or_else(String::new, |t| format!("{:.6}", time_error(t)));
            let decision = if report.accepted {
                "anchor"
            } else {
                "fallback"
            };
            println!(
                "{decision},{:.5},{:.5},{:.6},{:.6},{:.5},{:.5},{},{ties},{local:.9},{candidate}",
                error(first.free_time_ecef_m),
                error(first.fix.ecef_m),
                time_error(pre),
                time_error(first.fix.gps_tow_seconds),
                report.score,
                report.margin,
                report.shift_ms
            );
        }
    }
    Ok(())
}
