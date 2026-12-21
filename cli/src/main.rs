use pseudorange_core::{RawDecoder, SampleFormat};
use std::error::Error;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Error as IoError, ErrorKind, Read};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: pseudorange inspect <capture> --format <format> --sample-rate <Hz> [--if-hz <Hz>]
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
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("inspect") => {}
        _ => return Err(invalid("expected the inspect command").into()),
    }

    let path = args.next().ok_or_else(|| invalid("missing capture path"))?;
    if path == "--help" || path == "-h" {
        println!("{USAGE}");
        return Ok(());
    }
    let mut format: Option<SampleFormat> = None;
    let mut rate: Option<f64> = None;
    let mut if_hz: Option<f64> = None;
    while let Some(flag) = args.next() {
        let name = flag
            .to_str()
            .ok_or_else(|| invalid("option must be UTF-8"))?;
        let value = args
            .next()
            .and_then(|value: OsString| value.into_string().ok())
            .ok_or_else(|| invalid(format!("missing or invalid value for {name}")))?;
        match name {
            "--format" if format.is_none() => {
                format = Some(
                    value
                        .parse()
                        .map_err(|_| invalid(format!("unknown format {value}")))?,
                );
            }
            "--sample-rate" if rate.is_none() => rate = Some(value.parse()?),
            "--if-hz" if if_hz.is_none() => if_hz = Some(value.parse()?),
            _ => return Err(invalid(format!("unknown or repeated option {name}")).into()),
        }
    }

    let format = format.ok_or_else(|| invalid("missing --format"))?;
    let rate = rate.ok_or_else(|| invalid("missing --sample-rate"))?;
    let mut decoder = RawDecoder::new(format, rate, if_hz.unwrap_or(0.0))?;
    let mut file = File::open(path)?;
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
