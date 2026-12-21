//! Broadcast GPS orbit and clock model, IS-GPS-200N Tables 20-III and 20-IV.

pub const GPS_WEEK_SECONDS: f64 = 604_800.0;
pub const SPEED_OF_LIGHT: f64 = 299_792_458.0;
pub const GPS_L1_HZ: f64 = 1_575_420_000.0;
pub const EARTH_ROTATION_RATE: f64 = 7.292_115_146_7e-5;
const EARTH_GRAVITY: f64 = 3.986_005e14;
const RELATIVISTIC_CLOCK_CONSTANT: f64 = -4.442_807_633e-10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BroadcastEphemeris {
    pub prn: u8,
    pub week: i32,
    pub toe: f64,
    pub toc: f64,
    pub iode: u8,
    pub iodc: u16,
    pub health: u8,
    pub tgd: f64,
    pub af0: f64,
    pub af1: f64,
    pub af2: f64,
    pub crs: f64,
    pub delta_n: f64,
    pub mean_anomaly: f64,
    pub cuc: f64,
    pub eccentricity: f64,
    pub cus: f64,
    pub sqrt_a: f64,
    pub cic: f64,
    pub ascending_node: f64,
    pub cis: f64,
    pub inclination: f64,
    pub crc: f64,
    pub argument_perigee: f64,
    pub node_rate: f64,
    pub inclination_rate: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct SatelliteState {
    pub ecef_m: [f64; 3],
    pub velocity_mps: [f64; 3],
    /// SV clock time minus system time for the L1 C/A group delay.
    pub clock_bias_s: f64,
    pub clock_drift_sps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ionosphere {
    pub alpha: [f64; 4],
    pub beta: [f64; 4],
}

impl BroadcastEphemeris {
    /// Propagate at GPS system time of week. Angles are radians and distances
    /// metres. Velocities and clock drift use a centred one-second difference.
    pub fn state_at(&self, tow: f64) -> SatelliteState {
        let (ecef_m, clock_bias_s) = self.position_and_clock(tow);
        let (before_xyz, before_clock) = self.position_and_clock(tow - 0.5);
        let (after_xyz, after_clock) = self.position_and_clock(tow + 0.5);
        SatelliteState {
            ecef_m,
            velocity_mps: std::array::from_fn(|axis| after_xyz[axis] - before_xyz[axis]),
            clock_bias_s,
            clock_drift_sps: after_clock - before_clock,
        }
    }

    pub fn position_and_clock(&self, tow: f64) -> ([f64; 3], f64) {
        let tk = wrap_week(tow - self.toe);
        let a = self.sqrt_a * self.sqrt_a;
        let n = (EARTH_GRAVITY / a.powi(3)).sqrt() + self.delta_n;
        let mean_anomaly = (self.mean_anomaly + n * tk).rem_euclid(std::f64::consts::TAU);
        let mut eccentric_anomaly = mean_anomaly;
        for _ in 0..10 {
            let (sin, cos) = eccentric_anomaly.sin_cos();
            let change = (eccentric_anomaly - self.eccentricity * sin - mean_anomaly)
                / (1.0 - self.eccentricity * cos);
            eccentric_anomaly -= change;
            if change.abs() < 1e-13 {
                break;
            }
        }

        let (sin_e, cos_e) = eccentric_anomaly.sin_cos();
        let true_anomaly = ((1.0 - self.eccentricity * self.eccentricity).sqrt() * sin_e)
            .atan2(cos_e - self.eccentricity);
        let phi = true_anomaly + self.argument_perigee;
        let (sin_2phi, cos_2phi) = (2.0 * phi).sin_cos();
        let u = phi + self.cus * sin_2phi + self.cuc * cos_2phi;
        let radius =
            a * (1.0 - self.eccentricity * cos_e) + self.crs * sin_2phi + self.crc * cos_2phi;
        let inclination = self.inclination
            + self.inclination_rate * tk
            + self.cis * sin_2phi
            + self.cic * cos_2phi;
        let node = self.ascending_node + (self.node_rate - EARTH_ROTATION_RATE) * tk
            - EARTH_ROTATION_RATE * self.toe;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_node, cos_node) = node.sin_cos();
        let (sin_i, cos_i) = inclination.sin_cos();
        let x = radius * cos_u;
        let y = radius * sin_u;
        let position = [
            x * cos_node - y * cos_i * sin_node,
            x * sin_node + y * cos_i * cos_node,
            y * sin_i,
        ];

        let dt = wrap_week(tow - self.toc);
        let relativistic = RELATIVISTIC_CLOCK_CONSTANT * self.eccentricity * self.sqrt_a * sin_e;
        let clock = self.af0 + dt * (self.af1 + dt * self.af2) + relativistic - self.tgd;
        (position, clock)
    }
}

pub fn wrap_week(seconds: f64) -> f64 {
    (seconds + GPS_WEEK_SECONDS * 0.5).rem_euclid(GPS_WEEK_SECONDS) - GPS_WEEK_SECONDS * 0.5
}
