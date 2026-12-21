use pseudorange_core::{AcquisitionConfig, RawDecoder, SampleFormat, acquire};
use std::collections::HashSet;
use std::error::Error;
use std::fs::File;
use std::io::{Error as IoError, ErrorKind, Read};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: pseudorange <inspect|acquire> <capture> --format <format> --sample-rate <Hz> [--if-hz <Hz>]
Acquisition options: --periods <ms> --max-doppler <Hz> --doppler-step <Hz>
Formats: iq-i8, iq-i16, iq-f32, real-i8, real-i16, real-f32
Captures are headerless and little-endian. IQ values are interleaved I, Q.";

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("pseudorange: {error}\n\n{USAGE}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let is_search = match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("inspect") => false,
        Some("acquire") => true,
        _ => return Err(invalid("expected the inspect or acquire command").into()),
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
    let mut seen = HashSet::new();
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
            "--periods" if is_search => search.periods = value.parse()?,
            "--max-doppler" if is_search => search.max_doppler_hz = value.parse()?,
            "--doppler-step" if is_search => search.doppler_step_hz = value.parse()?,
            _ => return Err(invalid(format!("unknown option {name}")).into()),
        }
    }

    let format = format.ok_or_else(|| invalid("missing --format"))?;
    let rate = rate.ok_or_else(|| invalid("missing --sample-rate"))?;
    let decoder = RawDecoder::new(format, rate, if_hz)?;
    let file = File::open(path)?;
    if is_search {
        let bytes_needed = search.required_samples(rate)? * format.frame_bytes();
        let mut bytes = Vec::with_capacity(bytes_needed);
        file.take(bytes_needed as u64).read_to_end(&mut bytes)?;
        search_capture(&bytes, decoder, rate, search)
    } else {
        inspect(file, decoder, rate)
    }
}

fn search_capture(
    bytes: &[u8],
    mut decoder: RawDecoder,
    rate: f64,
    search: AcquisitionConfig,
) -> Result<(), Box<dyn Error>> {
    let mut samples = Vec::new();
    decoder.push(bytes, &mut samples)?;
    decoder.finish()?;
    let prns: Vec<_> = (1..=32).collect();
    let result = acquire(&samples, rate, &prns, search, None)?;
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

fn inspect(mut file: impl Read, mut decoder: RawDecoder, rate: f64) -> Result<(), Box<dyn Error>> {
    let mut bytes = vec![0; 64 * 1024];
    let mut samples = Vec::new();
    let mut count = 0_u64;
    let mut power = 0.0_f64;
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
        count += samples.len() as u64;
        for &[i, q] in &samples {
            power += f64::from(i).powi(2) + f64::from(q).powi(2);
        }
    }
    decoder.finish()?;
    if count == 0 {
        return Err(invalid("capture contains no samples").into());
    }
    println!("Samples: {count}");
    println!("Sample rate: {rate} Hz");
    println!("Duration: {:.9} s", count as f64 / rate);
    println!("Mean power (I² + Q²): {:.9}", power / count as f64);
    Ok(())
}

fn invalid(message: impl Into<String>) -> IoError {
    IoError::new(ErrorKind::InvalidInput, message.into())
}
