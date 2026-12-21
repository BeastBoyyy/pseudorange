use pseudorange_core::{
    BroadcastEphemeris, GPS_L1_HZ, Observation, SPEED_OF_LIGHT, checked_position, earth_rotation,
    solve_position,
};

fn ephemeris(prn: u8, ascending_node: f64, mean_anomaly: f64) -> BroadcastEphemeris {
    BroadcastEphemeris {
        prn,
        week: 2203,
        toe: 40_000.0,
        toc: 40_000.0,
        iode: 17,
        iodc: 17,
        health: 0,
        tgd: -1.4e-8,
        af0: -1.0e-4 + f64::from(prn) * 7.0e-6,
        af1: -5e-12,
        af2: 0.0,
        crs: 8.0,
        delta_n: 4.0e-9,
        mean_anomaly,
        cuc: 1e-6,
        eccentricity: 0.005,
        cus: -7e-6,
        sqrt_a: 5153.65,
        cic: -1e-8,
        ascending_node,
        cis: 3e-8,
        inclination: 0.96,
        crc: 225.0,
        argument_perigee: 0.3,
        node_rate: -8e-9,
        inclination_rate: -1e-10,
    }
}

fn range(ephemeris: BroadcastEphemeris, rx_tow: f64, receiver: [f64; 3]) -> (f64, f64) {
    let mut delay = 0.08;
    for _ in 0..8 {
        let sat = ephemeris.state_at(rx_tow - delay);
        let rotated = earth_rotation(sat.ecef_m, delay);
        delay = receiver
            .iter()
            .zip(rotated)
            .map(|(&a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt()
            / SPEED_OF_LIGHT;
    }
    let tx = rx_tow - delay;
    let clock = ephemeris.state_at(tx).clock_bias_s;
    (tx + clock, (delay - clock) * SPEED_OF_LIGHT)
}

#[test]
fn solves_position_time_and_doppler_velocity() {
    let reference = [4_840_402.0, -312_932.0, 4_128_949.0];
    let velocity = [17.0, -22.0, 5.0];
    let time = 41_550.25;
    let dt = 0.25;
    let mut observations = Vec::new();
    for prn in 1..=8 {
        let eph = ephemeris(prn, 0.83 * f64::from(prn), 0.43 * f64::from(prn * prn));
        let (sv_tow_seconds, _) = range(eph, time, reference);
        let forward = std::array::from_fn(|axis| reference[axis] + velocity[axis] * dt);
        let backward = std::array::from_fn(|axis| reference[axis] - velocity[axis] * dt);
        let range_rate =
            (range(eph, time + dt, forward).1 - range(eph, time - dt, backward).1) / (2.0 * dt);
        observations.push(Observation {
            ephemeris: eph,
            sv_tow_seconds,
            doppler_hz: Some(-range_rate * GPS_L1_HZ / SPEED_OF_LIGHT),
            cn0_db_hz: 44.0,
        });
    }

    let fix = solve_position(&observations, None, false).unwrap();
    let position_error = fix
        .ecef_m
        .iter()
        .zip(reference)
        .map(|(&a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt();
    let velocity_error = fix
        .velocity_mps
        .unwrap()
        .iter()
        .zip(velocity)
        .map(|(&a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt();
    eprintln!(
        "Ideal range model: position error {position_error:.6} m, velocity error {velocity_error:.6} m/s"
    );
    assert!(position_error < 0.01);
    assert!((fix.gps_tow_seconds - time).abs() < 1e-9);
    assert!(velocity_error < 0.1);
    assert!(solve_position(&observations[..3], None, false).is_err());
    let mut faulty = observations.clone();
    faulty[4].sv_tow_seconds -= 400.0 / SPEED_OF_LIGHT;
    let repaired = checked_position(&faulty, None, false).unwrap();
    assert_eq!(repaired.excluded_prn, Some(5));
    assert!(
        repaired
            .ecef_m
            .iter()
            .zip(reference)
            .all(|(&actual, expected)| (actual - expected).abs() < 0.02)
    );

    observations[7].ephemeris.prn = 1;
    assert!(solve_position(&observations, None, false).is_err());
}
