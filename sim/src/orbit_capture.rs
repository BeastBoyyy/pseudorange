//! Historical, file-only GPS capture generation for receiver validation.

use crate::nav_fixture::{nav_bit, norm, select_satellites};
use crate::{Noise, write_iq_f32};
use pseudorange_core::{
    BroadcastEphemeris, CA_CODE_LENGTH, CaCode, GPS_L1_HZ, GPS_WEEK_SECONDS, Ionosphere, RinexNav,
    SPEED_OF_LIGHT, atmospheric_delay, ca_code, earth_rotation, ecef_to_geodetic,
};
use std::f64::consts::TAU;
use std::io::{self, Write};

#[derive(Clone, Copy, Debug)]
pub struct OrbitCapture {
    pub sample_rate_hz: f64,
    pub duration_s: f64,
    pub week: i32,
    pub start_tow_seconds: f64,
    pub start_ecef_m: [f64; 3],
    pub velocity_mps: [f64; 3],
    pub seed: u64,
}

struct Channel {
    eph: BroadcastEphemeris,
    chips: CaCode,
    amplitude: f64,
    carrier_phase: f64,
    last_tow: f64,
}

pub fn write_orbit_capture(
    mut output: impl Write,
    nav: &RinexNav,
    config: OrbitCapture,
) -> io::Result<Vec<u8>> {
    let rate = config.sample_rate_hz;
    if !(1_800_000.0..=50_000_000.0).contains(&rate)
        || !(0.001..=3600.0).contains(&config.duration_s)
        || !(0.0..GPS_WEEK_SECONDS).contains(&config.start_tow_seconds)
        || config.week < 0
        || !config.velocity_mps.iter().all(|axis| axis.is_finite())
        || !(6_000_000.0..=6_800_000.0).contains(&norm(config.start_ecef_m))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid simulation geometry or capture length",
        ));
    }
    let setup = select_satellites(
        nav,
        config.week,
        config.start_tow_seconds,
        config.start_ecef_m,
    );
    if setup.len() < 4 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "fewer than four healthy satellites above 5 degrees",
        ));
    }
    let mut channels: Vec<_> = setup
        .into_iter()
        .map(|(eph, elevation_sin)| {
            let cn0 = 45.0 + 7.0 * elevation_sin;
            Channel {
                eph,
                chips: ca_code(eph.prn).unwrap(),
                amplitude: (10_f64.powf(cn0 / 10.0) / rate).sqrt(),
                carrier_phase: (f64::from(eph.prn) * 0.37).fract(),
                last_tow: transmit_tow(
                    eph,
                    config.start_tow_seconds,
                    config.start_ecef_m,
                    nav.ionosphere,
                ),
            }
        })
        .collect();
    let length = (rate * config.duration_s).round() as usize;
    let block = (rate / 1000.0).round() as usize;
    let mut rng = Noise(config.seed);
    let mut samples = Vec::with_capacity(block);
    for start in (0..length).step_by(block) {
        let count = block.min(length - start);
        let seconds = (start + count) as f64 / rate;
        let next_tow = config.start_tow_seconds + seconds;
        let receiver = std::array::from_fn(|axis| {
            config.start_ecef_m[axis] + config.velocity_mps[axis] * seconds
        });
        samples.clear();
        samples.resize_with(count, || rng.complex_normal());
        for channel in &mut channels {
            let next_transmit = transmit_tow(channel.eph, next_tow, receiver, nav.ionosphere);
            channel.add(&mut samples, next_transmit, rate, nav.ionosphere);
        }
        write_iq_f32(&mut output, &samples)?;
    }
    Ok(channels
        .into_iter()
        .map(|channel| channel.eph.prn)
        .collect())
}

impl Channel {
    fn add(
        &mut self,
        samples: &mut [[f32; 2]],
        next_tow: f64,
        sample_rate: f64,
        ionosphere: Option<Ionosphere>,
    ) {
        let rate = (next_tow - self.last_tow) / samples.len() as f64;
        let period = CA_CODE_LENGTH as f64;
        let mut code_phase = (self.last_tow * 1000.0).rem_euclid(1.0) * period;
        let code_step = rate * 1_023_000.0;
        let carrier_step = (rate - sample_rate.recip()) * GPS_L1_HZ;
        let (delta_sin, delta_cos) = (TAU * carrier_step).sin_cos();
        let (mut imag, mut real) = (TAU * self.carrier_phase).sin_cos();
        let symbol = self.last_tow * 50.0;
        let index = symbol.floor() as i64;
        let symbol_change = (((index + 1) as f64 - symbol) / (rate * 50.0)).ceil() as usize;
        let mut bit = nav_bit(self.eph, ionosphere, index) as f64;
        for (index_in_block, sample) in samples.iter_mut().enumerate() {
            if index_in_block == symbol_change {
                bit = nav_bit(self.eph, ionosphere, index + 1) as f64;
            }
            let chip = f64::from(self.chips[code_phase as usize % CA_CODE_LENGTH]);
            let amplitude = self.amplitude * bit * chip;
            sample[0] += (real * amplitude) as f32;
            sample[1] += (imag * amplitude) as f32;
            let next_real = real * delta_cos - imag * delta_sin;
            imag = imag * delta_cos + real * delta_sin;
            real = next_real;
            code_phase += code_step;
            if code_phase >= period {
                code_phase -= period;
            }
        }
        self.carrier_phase =
            (self.carrier_phase + carrier_step * samples.len() as f64).rem_euclid(1.0);
        self.last_tow = next_tow;
    }
}

fn transmit_tow(
    ephemeris: BroadcastEphemeris,
    rx_tow: f64,
    receiver: [f64; 3],
    model: Option<Ionosphere>,
) -> f64 {
    let geodetic = ecef_to_geodetic(receiver);
    let mut travel = 0.075;
    let mut clock = 0.0;
    for _ in 0..3 {
        let (sat, sat_clock) = ephemeris.position_and_clock(rx_tow - travel);
        let rotated = earth_rotation(sat, travel);
        let delta = std::array::from_fn(|axis| rotated[axis] - receiver[axis]);
        let distance = norm(delta);
        let delay = atmospheric_delay(
            geodetic,
            delta.map(|axis| axis / distance),
            rx_tow,
            model,
            true,
        );
        travel = (distance + delay) / SPEED_OF_LIGHT;
        clock = sat_clock;
    }
    rx_tow - travel + clock
}
