#[cfg(feature = "native-gpu")]
mod gpu;

use pseudorange_core::{
    AcquisitionConfig, Navigator, RawDecoder, Receiver, RinexNav, Sample, SampleFormat, acquire,
    snapshot_position,
};
use std::collections::HashSet;
use std::error::Error;
use std::fs::File;
use std::io::{Error as IoError, ErrorKind, Read};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: pseudorange <inspect|acquire|track|decode|solve|snapshot|bursts|monitor> <capture> --format <format> --sample-rate <Hz> [--if-hz <Hz>]
Solve options: --nav <RINEX> --gps-week <week> [--tropo on|off]
Burst options: --interval-ms <spacing, default 1000> [--tropo on|off] plus snapshot options
Bursts default to 8 ms, a 250 Hz search step, and CSV output with separate probe byte counts.
Snapshot options: --nav <RINEX> --gps-tow <approximate-seconds> [--gps-week <week>]
Acquisition options: [--backend cpu|gpu] --periods <ms> --max-doppler <Hz> --doppler-step <Hz>
Formats: iq-i8, iq-i16, iq-f32, real-i8, real-i16, real-f32
Captures are headerless and little-endian. IQ values are interleaved I, Q.";

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("pseudorange: {error}\n\n{USAGE}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Inspect,
    Acquire,
    Track,
    Decode,
    Solve,
    Snapshot,
    Bursts,
    Monitor,
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let command = match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("inspect") => Command::Inspect,
        Some("acquire") => Command::Acquire,
        Some("track") => Command::Track,
        Some("decode") => Command::Decode,
        Some("solve") => Command::Solve,
        Some("bursts") => Command::Bursts,
        Some("snapshot") => Command::Snapshot,
        Some("monitor") => Command::Monitor,
        _ => {
            return Err(invalid(
                "expected inspect, acquire, track, decode, solve, snapshot, bursts or monitor",
            )
            .into());
        }
    };

    let path = args.next().ok_or_else(|| invalid("missing capture path"))?;
    if path == "--help" || path == "-h" {
        println!("{USAGE}");
        return Ok(());
    }
    let mut format: Option<SampleFormat> = None;
    let mut rate: Option<f64> = None;
    let mut if_hz = 0.0;
    let mut search = AcquisitionConfig::default();
    if command == Command::Bursts {
        search.periods = 8;
        search.doppler_step_hz = 250;
    }
    let mut seen = HashSet::new();
    let mut nav = None;
    let mut gps_week = None;
    let mut gps_tow = None;
    let mut gpu = false;
    let mut tropo = true;
    let mut interval_ms = 1000;
    while let Some(flag) = args.next() {
        let name = flag
            .into_string()
            .map_err(|_| invalid("option must be UTF-8"))?;
        if !seen.insert(name.clone()) {
            return Err(invalid(format!("repeated option {name}")).into());
        }
        let value = args
            .next()
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| invalid(format!("missing or invalid value for {name}")))?;
        match name.as_str() {
            "--format" => {
                format = Some(
                    value
                        .parse()
                        .map_err(|_| invalid(format!("unknown format {value}")))?,
                );
            }
            "--sample-rate" => rate = Some(value.parse()?),
            "--if-hz" => if_hz = value.parse()?,
            "--periods" if !matches!(command, Command::Inspect) => {
                search.periods = value.parse()?
            }
            "--max-doppler" if !matches!(command, Command::Inspect) => {
                search.max_doppler_hz = value.parse()?
            }
            "--doppler-step" if !matches!(command, Command::Inspect) => {
                search.doppler_step_hz = value.parse()?
            }
            "--nav"
                if matches!(
                    command,
                    Command::Solve | Command::Snapshot | Command::Bursts | Command::Monitor
                ) =>
            {
                nav = Some(RinexNav::parse(&std::fs::read_to_string(value)?)?)
            }
            "--gps-week"
                if matches!(
                    command,
                    Command::Solve | Command::Snapshot | Command::Bursts | Command::Monitor
                ) =>
            {
                gps_week = Some(value.parse::<i32>()?)
            }
            "--gps-tow" if matches!(command, Command::Snapshot | Command::Bursts) => {
                gps_tow = Some(value.parse::<f64>()?)
            }
            "--interval-ms" if command == Command::Bursts => interval_ms = value.parse()?,
            "--tropo" if matches!(command, Command::Solve | Command::Bursts) => {
                tropo = match value.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(invalid("tropo must be on or off").into()),
                };
            }
            "--backend" if command == Command::Acquire => {
                gpu = match value.as_str() {
                    "cpu" => false,
                    "gpu" => true,
                    _ => return Err(invalid("backend must be cpu or gpu").into()),
                };
            }
            _ => return Err(invalid(format!("unknown option {name}")).into()),
        }
    }

    let format = format.ok_or_else(|| invalid("missing --format"))?;
    let rate = rate.ok_or_else(|| invalid("missing --sample-rate"))?;
    let decoder = RawDecoder::new(format, rate, if_hz)?;
    let file = File::open(path)?;
    match command {
        Command::Acquire => {
            let bytes_needed = search.required_samples(rate)? * format.frame_bytes();
            let mut bytes = Vec::with_capacity(bytes_needed);
            file.take(bytes_needed as u64).read_to_end(&mut bytes)?;
            search_capture(&bytes, decoder, rate, search, gpu)
        }
        Command::Inspect => inspect(file, decoder, rate),
        Command::Bursts => {
            let nav = nav.ok_or_else(|| invalid("bursts requires --nav"))?;
            let tow = gps_tow.ok_or_else(|| invalid("bursts requires --gps-tow"))?;
            let week = gps_week.unwrap_or(nav.records[0].week);
            let receiver =
                pseudorange_core::BurstReceiver::new(rate, nav, week, tow, search, tropo)?;
            bursts(file, format, rate, if_hz, search, interval_ms, receiver)
        }
        Command::Snapshot => {
            let nav = nav.ok_or_else(|| invalid("snapshot requires --nav"))?;
            let tow = gps_tow.ok_or_else(|| invalid("snapshot requires --gps-tow"))?;
            let week = gps_week.unwrap_or(nav.records[0].week);
            let bytes_needed = search.required_samples(rate)? * format.frame_bytes();
            let mut bytes = Vec::with_capacity(bytes_needed);
            file.take(bytes_needed as u64).read_to_end(&mut bytes)?;
            let mut decoder = decoder;
            let mut samples = Vec::new();
            decoder.push(&bytes, &mut samples)?;
            decoder.finish()?;
            let solution = snapshot_position(&samples, rate, &nav, week, tow, search)?;
            println!(
                "Snapshot: {} ms, {} acquired PRNs",
                search.periods,
                solution.peaks.len()
            );
            println!("Coarse ECEF (m): {:?}", solution.coarse_ecef_m);
            print_fix(week, solution.fix);
            Ok(())
        }
        Command::Track | Command::Decode | Command::Solve | Command::Monitor => {
            let reference_week = gps_week
                .or_else(|| nav.as_ref()?.records.first().map(|record| record.week))
                .unwrap_or_else(current_gps_week);
            if reference_week < 0 {
                return Err(invalid("GPS week must be nonnegative").into());
            }
            let mut navigator = Navigator::new(rate, reference_week, nav);
            navigator.set_troposphere(tropo);
            track_capture(file, decoder, rate, search, command, navigator)
        }
    }
}

fn search_capture(
    bytes: &[u8],
    mut decoder: RawDecoder,
    rate: f64,
    search: AcquisitionConfig,
    gpu: bool,
) -> Result<(), Box<dyn Error>> {
    let mut samples = Vec::new();
    decoder.push(bytes, &mut samples)?;
    decoder.finish()?;
    let prns: Vec<_> = (1..=32).collect();
    let begin = std::time::Instant::now();
    let result = if gpu {
        #[cfg(feature = "native-gpu")]
        {
            gpu::acquire(&samples, rate, search)?
        }
        #[cfg(not(feature = "native-gpu"))]
        {
            return Err(invalid("GPU support requires building with --features native-gpu").into());
        }
    } else {
        acquire(&samples, rate, &prns, search, None)?
    };
    eprintln!(
        "Acquisition elapsed: {:.3} ms",
        begin.elapsed().as_secs_f64() * 1000.0
    );
    println!("Peak-to-mean threshold: {:.3}", result.threshold);
    println!("PRN    delay (chips)    Doppler (Hz)    peak/mean");
    for peak in &result.detections {
        println!(
            "{:3}    {:13.3}    {:12.0}    {:9.3}",
            peak.prn, peak.code_delay_chips, peak.doppler_hz, peak.peak_to_mean,
        );
    }
    if result.detections.is_empty() {
        println!("No detections.");
    }
    Ok(())
}

fn inspect(file: impl Read, decoder: RawDecoder, rate: f64) -> Result<(), Box<dyn Error>> {
    let mut count = 0_u64;
    let mut power = 0.0_f64;
    read_samples(file, decoder, |samples| {
        count += samples.len() as u64;
        for &[i, q] in samples {
            power += f64::from(i).powi(2) + f64::from(q).powi(2);
        }
        Ok(())
    })?;
    if count == 0 {
        return Err(invalid("capture contains no samples").into());
    }
    println!("Samples: {count}");
    println!("Sample rate: {rate} Hz");
    println!("Duration: {:.9} s", count as f64 / rate);
    println!("Mean power (I² + Q²): {:.9}", power / count as f64);
    Ok(())
}

fn track_capture(
    file: impl Read,
    decoder: RawDecoder,
    rate: f64,
    settings: AcquisitionConfig,
    command: Command,
    mut navigator: Navigator,
) -> Result<(), Box<dyn Error>> {
    let mut receiver = Receiver::new(rate, settings, (1..=32).collect(), None)?;
    let mut epochs = Vec::new();
    let mut summaries = [None; 33];
    let mut frames = 0;
    let mut processed = 0;
    let mut next_check = rate as usize;
    read_samples(file, decoder, |samples| {
        epochs.clear();
        receiver.push(samples, &mut epochs)?;
        for &epoch in &epochs {
            let summary = summaries[usize::from(epoch.prn)].get_or_insert((0, 0, epoch));
            summary.0 += 1;
            summary.1 += usize::from(epoch.locked);
            summary.2 = epoch;
            if command != Command::Track
                && let Some(frame) = navigator.push(epoch)
            {
                frames += 1;
                println!(
                    "PRN {:02} subframe {} TOW {} s (next), end sample {:.3}",
                    epoch.prn, frame.id, frame.next_tow_seconds, frame.end_sample
                );
            }
        }
        processed += samples.len();
        if command == Command::Monitor && processed >= next_check {
            next_check += rate as usize;
            if let Ok(result) = navigator.integrity_scores(&[]) {
                println!(
                    "Integrity at {:.3} s: {} (score {:.3}, clock {:.3}, strengths {:.3}, range {:.3}, Doppler {:.3})",
                    processed as f64 / rate,
                    if result.maximum() >= 1.0 {
                        "alert"
                    } else {
                        "within thresholds"
                    },
                    result.maximum(),
                    result.clock,
                    result.uniform_strength,
                    result.range,
                    result.doppler
                );
            }
        }
        Ok(())
    })?;
    let acquisition = receiver
        .acquisition()
        .ok_or_else(|| invalid("capture ends before the acquisition window"))?;
    println!("Acquired {} channels.", acquisition.detections.len());
    if command != Command::Track {
        println!("Decoded {frames} parity-verified subframes.");
    }
    println!("PRN    tracked ms    locked ms    C/N0 (dB-Hz)    Doppler (Hz)");
    for (count, locked, epoch) in summaries.into_iter().flatten() {
        println!(
            "{:3}    {count:10}    {locked:9}    {:12.2}    {:12.2}",
            epoch.prn, epoch.cn0_db_hz, epoch.doppler_hz
        );
    }
    if command == Command::Solve {
        let (week, fix) = navigator.fix()?;
        print_fix(week, fix);
    }
    Ok(())
}

fn read_samples(
    mut file: impl Read,
    mut decoder: RawDecoder,
    mut consume: impl FnMut(&[Sample]) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let mut bytes = vec![0; 64 * 1024];
    let mut samples = Vec::new();
    loop {
        let read = match file.read(&mut bytes) {
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            result => result?,
        };
        if read == 0 {
            break;
        }
        samples.clear();
        decoder.push(&bytes[..read], &mut samples)?;
        consume(&samples)?;
    }
    Ok(decoder.finish()?)
}

fn invalid(message: impl Into<String>) -> IoError {
    IoError::new(ErrorKind::InvalidInput, message.into())
}

fn current_gps_week() -> i32 {
    let unix_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    (unix_seconds.saturating_sub(315_964_800) / 604_800) as i32
}

fn print_fix(week: i32, fix: pseudorange_core::Fix) {
    println!("GPS week {week}, TOW {:.9} s", fix.gps_tow_seconds);
    println!(
        "ECEF (m): {:.3}, {:.3}, {:.3}",
        fix.ecef_m[0], fix.ecef_m[1], fix.ecef_m[2]
    );
    println!(
        "WGS84: {:.9}, {:.9}, height {:.3} m",
        fix.geodetic.latitude_deg, fix.geodetic.longitude_deg, fix.geodetic.height_m
    );
    if let Some(velocity) = fix.velocity_mps {
        println!(
            "ECEF velocity (m/s): {:.4}, {:.4}, {:.4}",
            velocity[0], velocity[1], velocity[2]
        );
    }
    if let Some(prn) = fix.excluded_prn {
        println!("Residual check excluded PRN {prn:02}");
    }
    for (prn, residual) in fix.residuals_m {
        println!("PRN {prn:02} residual {residual:+.3} m");
    }
}

fn bursts(
    mut file: File,
    format: SampleFormat,
    rate: f64,
    if_hz: f64,
    search: AcquisitionConfig,
    interval_ms: u32,
    mut rx: pseudorange_core::BurstReceiver,
) -> Result<(), Box<dyn Error>> {
    use std::io::{Seek, SeekFrom};
    use std::time::Instant;
    let width = format.frame_bytes() as u64;
    let total = file.metadata()?.len();
    let frames = search.required_samples(rate)? as u64;
    if !total.is_multiple_of(width) || total / width < frames {
        return Err(invalid("incomplete burst capture").into());
    }
    if interval_ms as f64 * rate / 1000.0 < frames as f64 {
        return Err(invalid("burst interval must span a full window").into());
    }
    let mut bytes = vec![0; (frames * width) as usize];
    let mut samples = Vec::with_capacity(frames as usize);
    let mut count = 0;
    let mut clock_status = "free";
    println!(
        "sample,bytes_read,elapsed_ms,mode,week,tow,satellites,x_m,y_m,z_m,raw_x_m,raw_y_m,raw_z_m,free_x_m,free_y_m,free_z_m,clock_bytes,clock_status,shift_ms,score,margin"
    );
    for index in 0u64.. {
        let sample = (index as f64 * f64::from(interval_ms) * rate / 1000.0).round() as u64;
        if sample > total / width - frames {
            break;
        }
        let start = Instant::now();
        file.seek(SeekFrom::Start(sample * width))?;
        file.read_exact(&mut bytes)?;
        samples.clear();
        let mut decoder = RawDecoder::new(format, rate, if_hz)?;
        decoder.push(&bytes, &mut samples)?;
        decoder.finish()?;
        let mut result = rx.push(sample, &samples);
        let mut clock_bytes = 0;
        let mut details = ",,".to_string();
        if count == 0
            && let Ok(first) = result.as_mut()
            && let Some((offsets, len)) = rx.clock_plan(total / width)
        {
            let stride = len * width as usize;
            clock_bytes = offsets.len() * stride;
            let mut probes = vec![0; clock_bytes];
            for (start, pulse) in offsets.iter().zip(probes.chunks_exact_mut(stride)) {
                file.seek(SeekFrom::Start(*start * width))?;
                file.read_exact(pulse)?;
            }
            if let Some(report) = rx.calibrate(first, total / width, &probes, format, if_hz) {
                clock_status = if report.accepted {
                    "anchored"
                } else {
                    "rejected"
                };
                details = format!(
                    "{},{:.5},{:.5}",
                    report.shift_ms, report.score, report.margin
                );
            }
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        print!("{sample},{},{ms:.4},", bytes.len());
        match result {
            Ok(solution) => {
                let mode = if solution.acquired {
                    "search"
                } else {
                    "bridge"
                };
                let [x, y, z] = solution.fix.ecef_m;
                let [u, v, w] = solution.free_time_ecef_m;
                let raw = solution.unsmoothed_ecef_m.map_or_else(
                    || ",,".to_string(),
                    |[a, b, c]| format!("{a:.5},{b:.5},{c:.5}"),
                );
                println!(
                    "{mode},{},{:.9},{},{x:.5},{y:.5},{z:.5},{raw},{u:.5},{v:.5},{w:.5},{clock_bytes},{clock_status},{details}",
                    solution.gps_week,
                    solution.fix.gps_tow_seconds,
                    solution.fix.residuals_m.len()
                );
                count += 1;
            }
            Err(error) => {
                eprintln!("sample {sample}: {error}");
                println!("missing,,,,,,,,,,,,,{clock_bytes},{clock_status},{details}");
            }
        }
    }
    if count == 0 {
        return Err(invalid("no burst produced a fix").into());
    }
    Ok(())
}
