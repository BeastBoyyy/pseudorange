use pseudorange_sim::{CaptureConfig, Signal, render, write_iq_f32};
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("pseudorange-sim: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let Some(path) = args.next() else {
        println!("Usage: pseudorange-sim <output.iq>");
        return Ok(());
    };
    if path == "--help" || path == "-h" {
        println!("Usage: pseudorange-sim <output.iq>");
        return Ok(());
    }
    if args.next().is_some() {
        return Err("expected a single output path".into());
    }
    let samples = render(
        CaptureConfig {
            sample_rate_hz: 4_000_000.0,
            sample_count: 40_000,
            seed: 17,
        },
        &[
            Signal {
                prn: 4,
                code_delay_chips: 71.0,
                doppler_hz: 1000.0,
                cn0_db_hz: 45.0,
            },
            Signal {
                prn: 22,
                code_delay_chips: 991.0,
                doppler_hz: -2000.0,
                cn0_db_hz: 43.0,
            },
        ],
    )?;
    let mut output = BufWriter::new(File::options().create_new(true).write(true).open(path)?);
    write_iq_f32(&mut output, &samples)?;
    output.flush()?;
    println!(
        "Wrote {} iq-f32 frames at 4000000 Hz (PRNs 4 and 22)",
        samples.len()
    );
    Ok(())
}
