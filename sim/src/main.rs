use pseudorange_core::RinexNav;
use pseudorange_sim::{
    CaptureConfig, OrbitCapture, Signal, render, write_iq_f32, write_orbit_capture,
};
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
        println!(
            "Usage: pseudorange-sim <output.iq>\n       pseudorange-sim --orbit <navigation.rnx> <output.iq> <week> <GPS TOW> <seconds> <x,y,z> [<vx,vy,vz>] [<rate Hz>]"
        );
        return Ok(());
    };
    if path == "--orbit" {
        let args = args.collect::<Vec<_>>();
        return orbit(&args);
    }
    if path == "--help" || path == "-h" {
        println!(
            "Usage: pseudorange-sim <output.iq>\n       pseudorange-sim --orbit <navigation.rnx> <output.iq> <week> <GPS TOW> <seconds> <x,y,z> [<vx,vy,vz>] [<rate Hz>]"
        );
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

fn orbit(args: &[std::ffi::OsString]) -> Result<(), Box<dyn Error>> {
    if !(6..=8).contains(&args.len()) {
        return Err("expected RINEX, output, GPS week, time of week, seconds, ECEF and optional ECEF velocity and rate".into());
    }
    let argument = |index: usize| {
        args[index]
            .to_str()
            .ok_or("simulation values must be UTF-8")
    };
    let navigation = RinexNav::parse(&std::fs::read_to_string(&args[0])?)?;
    let sample_rate_hz = if args.len() > 7 {
        argument(7)?.parse()?
    } else {
        4_000_000.0
    };
    let config = OrbitCapture {
        sample_rate_hz,
        week: argument(2)?.parse()?,
        start_tow_seconds: argument(3)?.parse()?,
        duration_s: argument(4)?.parse()?,
        start_ecef_m: coordinates(argument(5)?)?,
        velocity_mps: if args.len() > 6 {
            coordinates(argument(6)?)?
        } else {
            [0.0; 3]
        },
        seed: 17,
    };
    let output = File::options()
        .create_new(true)
        .write(true)
        .open(&args[1])?;
    let mut output = BufWriter::new(output);
    let channels = write_orbit_capture(&mut output, &navigation, config)?;
    output.flush()?;
    println!(
        "Wrote {} s of iq-f32 at {} Hz, week {}, TOW {}, PRNs {:?}",
        config.duration_s, config.sample_rate_hz, config.week, config.start_tow_seconds, channels
    );
    Ok(())
}

fn coordinates(text: &str) -> Result<[f64; 3], Box<dyn Error>> {
    let values: Vec<_> = text.split(',').map(str::parse).collect::<Result<_, _>>()?;
    values
        .try_into()
        .map_err(|_| "expected 3 comma-separated coordinates".into())
}
