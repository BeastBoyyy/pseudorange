use pseudorange_core::{
    AcquisitionConfig, Navigator, RawDecoder, Receiver, RinexNav, SampleFormat,
};
use std::error::Error;
use std::fs::File;
use std::io::Read;

type Axis = [f64; 3];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 8 {
        return Err("usage: capture_metrics <iq> <format> <rinex-reference> <week> <rate> <x,y,z> <vx,vy,vz> <tropo true|false>".into());
    }
    let format: SampleFormat = args[1].parse()?;
    let reference = RinexNav::parse(&std::fs::read_to_string(&args[2])?)?;
    let week: i32 = args[3].parse()?;
    let rate: f64 = args[4].parse()?;
    let initial = axes(&args[5])?;
    let velocity = axes(&args[6])?;
    let tropo: bool = args[7].parse()?;
    let config = AcquisitionConfig {
        doppler_step_hz: 250,
        ..AcquisitionConfig::default()
    };

    let mut decoder = RawDecoder::new(format, rate, 0.0)?;
    let mut receiver = Receiver::new(rate, config, (1..=32).collect(), None)?;
    let mut navigator = Navigator::new(rate, week, None);
    navigator.set_troposphere(tropo);
    let mut file = File::open(&args[0])?;
    let mut buffer = vec![0; 64 * 1024];
    let mut samples = Vec::new();
    let mut epochs = Vec::new();
    let mut total = 0;
    let mut next = (rate / 2.0).round() as usize;
    let mut solutions = 0;
    println!(
        "capture_seconds,satellites,position_error_m,velocity_error_mps,ephemeris_count,max_broadcast_state_delta_m,max_broadcast_clock_delta_s"
    );
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        samples.clear();
        epochs.clear();
        decoder.push(&buffer[..read], &mut samples)?;
        receiver.push(&samples, &mut epochs)?;
        for &epoch in &epochs {
            navigator.push(epoch);
        }
        total += samples.len();
        if total < next {
            continue;
        }
        next += (rate / 2.0).round() as usize;
        let (Ok((_, fix)), Ok((_, sample, observations))) =
            (navigator.fix(), navigator.observations())
        else {
            continue;
        };
        let seconds = sample / rate;
        let truth = std::array::from_fn(|axis| initial[axis] + velocity[axis] * seconds);
        let position_error = distance(fix.ecef_m, truth);
        let velocity_error = fix
            .velocity_mps
            .map_or(f64::NAN, |estimated| distance(estimated, velocity));
        let mut compared = 0;
        let mut state_error = 0.0_f64;
        let mut clock_error = 0.0_f64;
        for observation in observations {
            let eph = observation.ephemeris;
            let Some(expected) = reference.records.iter().find(|reference| {
                reference.prn == eph.prn
                    && reference.week == eph.week
                    && reference.toe == eph.toe
                    && reference.iodc == eph.iodc
            }) else {
                continue;
            };
            let (expected_xyz, expected_clock) =
                expected.position_and_clock(observation.sv_tow_seconds);
            let (decoded_xyz, decoded_clock) = eph.position_and_clock(observation.sv_tow_seconds);
            compared += 1;
            state_error = state_error.max(distance(decoded_xyz, expected_xyz));
            clock_error = clock_error.max((decoded_clock - expected_clock).abs());
        }
        println!(
            "{seconds:.6},{},{position_error:.6},{velocity_error:.6},{compared},{state_error:.9},{clock_error:.3e}",
            fix.residuals_m.len()
        );
        solutions += 1;
    }
    decoder.finish()?;
    if solutions == 0 {
        return Err("no complete navigation fixes in capture".into());
    }
    Ok(())
}

fn axes(text: &str) -> Result<Axis, Box<dyn Error>> {
    text.split(',')
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()?
        .try_into()
        .map_err(|_| "expected three comma-separated axes".into())
}

fn distance(a: Axis, b: Axis) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}
