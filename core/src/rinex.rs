//! RINEX 2 GPS and RINEX 3 mixed broadcast navigation input.

use crate::{BroadcastEphemeris, GPS_WEEK_SECONDS, Ionosphere};
use std::fmt;

#[derive(Clone, Debug)]
pub struct RinexNav {
    pub records: Vec<BroadcastEphemeris>,
    pub ionosphere: Option<Ionosphere>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RinexError {
    line: usize,
    reason: &'static str,
}

impl fmt::Display for RinexError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "RINEX navigation line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for RinexError {}

impl RinexNav {
    pub fn parse(input: &str) -> Result<Self, RinexError> {
        let mut lines = input.lines().enumerate().peekable();
        let (_, version_line) = lines.next().ok_or_else(|| error(0, "empty file"))?;
        let version = number(version_line.get(..9)).ok_or_else(|| error(0, "invalid version"))?;
        if !(2.0..4.0).contains(&version) {
            return Err(error(0, "expected RINEX 2 or 3 navigation input"));
        }
        let legacy = version < 3.0;
        if version_line.as_bytes().get(20) != Some(&b'N') {
            return Err(error(0, "expected a navigation file"));
        }

        let mut alpha = None;
        let mut beta = None;
        let mut found_end = false;
        for (_, line) in lines.by_ref() {
            let header = line.get(60..).unwrap_or("").trim();
            if header == "END OF HEADER" {
                found_end = true;
                break;
            }
            match (legacy, header, line.get(..4)) {
                (true, "ION ALPHA", _) => alpha = coefficients(line.get(0..60)),
                (true, "ION BETA", _) => beta = coefficients(line.get(0..60)),
                (false, "IONOSPHERIC CORR", Some("GPSA")) => alpha = coefficients(line.get(4..60)),
                (false, "IONOSPHERIC CORR", Some("GPSB")) => beta = coefficients(line.get(4..60)),
                _ => {}
            }
        }
        if !found_end {
            return Err(error(0, "no END OF HEADER record"));
        }

        let mut records = Vec::new();
        let clock_offset = if legacy { 22 } else { 23 };
        let orbit_offset = if legacy { 3 } else { 4 };
        while let Some((index, line)) = lines.next() {
            if line.trim().is_empty() {
                continue;
            }
            if !legacy && !line.starts_with('G') {
                if !line.as_bytes()[0].is_ascii_uppercase() {
                    return Err(error(index, "unexpected navigation continuation"));
                }
                while lines.peek().is_some_and(|(_, next)| next.starts_with(' ')) {
                    lines.next();
                }
                continue;
            }
            let epoch = line
                .get(..clock_offset)
                .ok_or_else(|| error(index, "truncated clock epoch"))?;
            let (prn, toc) = parse_epoch(epoch, legacy)
                .ok_or_else(|| error(index, "invalid GPS clock epoch"))?;
            let [af0, af1, af2] = fields::<3>(line, clock_offset)
                .ok_or_else(|| error(index, "invalid clock coefficients"))?;
            let mut orbit = [[0.0; 4]; 6];
            for row in &mut orbit {
                let (row_index, row_text) = lines
                    .next()
                    .ok_or_else(|| error(index, "truncated GPS orbit"))?;
                *row = fields::<4>(row_text, orbit_offset)
                    .ok_or_else(|| error(row_index, "invalid GPS orbit fields"))?;
            }
            let last = lines
                .next()
                .ok_or_else(|| error(index, "missing GPS transmission-time record"))?;
            if !last.1.starts_with(' ') {
                return Err(error(last.0, "invalid GPS transmission time record"));
            }

            let [
                [iode, crs, delta_n, mean_anomaly],
                [cuc, eccentricity, cus, sqrt_a],
                [toe, cic, ascending_node, cis],
                [inclination, crc, argument_perigee, node_rate],
                [inclination_rate, _, week, _],
                [_, health, tgd, iodc],
            ] = orbit;
            if !(0.0..1.0).contains(&eccentricity)
                || !(2530.0..8192.0).contains(&sqrt_a)
                || !(0.0..GPS_WEEK_SECONDS).contains(&toe)
                || !in_integer_range(week, i32::MAX as f64)
                || !in_integer_range(iode, 255.0)
                || !in_integer_range(iodc, 1023.0)
                || !in_integer_range(health, 63.0)
            {
                return Err(error(index, "invalid GPS ephemeris range"));
            }
            records.push(BroadcastEphemeris {
                prn,
                week: week as i32,
                toc,
                toe,
                iode: iode as u8,
                iodc: iodc as u16,
                health: health as u8,
                af0,
                af1,
                af2,
                tgd,
                crs,
                delta_n,
                mean_anomaly,
                cuc,
                eccentricity,
                cus,
                sqrt_a,
                cic,
                ascending_node,
                cis,
                inclination,
                crc,
                argument_perigee,
                node_rate,
                inclination_rate,
            });
        }
        if records.is_empty() {
            return Err(error(0, "file has no GPS ephemerides"));
        }
        Ok(Self {
            records,
            ionosphere: alpha
                .zip(beta)
                .map(|(alpha, beta)| Ionosphere { alpha, beta }),
        })
    }

    /// Select the nearest healthy ephemeris within four hours of its toe.
    pub fn ephemeris(&self, prn: u8, week: i32, tow: f64) -> Option<&BroadcastEphemeris> {
        self.records
            .iter()
            .filter_map(|record| {
                let age = ((f64::from(week) - f64::from(record.week)) * GPS_WEEK_SECONDS + tow
                    - record.toe)
                    .abs();
                (record.prn == prn && record.health == 0 && age <= 14_400.0)
                    .then_some((age, record))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, record)| record)
    }
}

fn error(index: usize, reason: &'static str) -> RinexError {
    RinexError {
        line: index + 1,
        reason,
    }
}

fn in_integer_range(value: f64, upper: f64) -> bool {
    (0.0..=upper).contains(&value) && value.fract() == 0.0
}

fn parse_epoch(text: &str, legacy: bool) -> Option<(u8, f64)> {
    let mut tokens = text.split_ascii_whitespace();
    let code = tokens.next()?;
    let prn: u8 = if legacy {
        code
    } else {
        code.strip_prefix('G')?
    }
    .parse()
    .ok()?;
    let mut year: i32 = tokens.next()?.parse().ok()?;
    if legacy {
        year += if year < 80 { 2000 } else { 1900 };
    }
    let month: usize = tokens.next()?.parse().ok()?;
    let day: i32 = tokens.next()?.parse().ok()?;
    let hour: u8 = tokens.next()?.parse().ok()?;
    let minute: u8 = tokens.next()?.parse().ok()?;
    let second = number(tokens.next())?;
    if !(1..=99).contains(&prn)
        || !(1980..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || hour >= 24
        || minute >= 60
        || !(0.0..60.0).contains(&second)
    {
        return None;
    }

    let leap = |year| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=months[month - 1]).contains(&day) {
        return None;
    }
    let prior_year_days: i32 = (1980..year)
        .map(|year| if leap(year) { 366 } else { 365 })
        .sum();
    let days_since_gps_epoch = prior_year_days + months[..month - 1].iter().sum::<i32>() + day - 6;
    if days_since_gps_epoch < 0 {
        return None;
    }
    let toc = f64::from(days_since_gps_epoch % 7) * 86_400.0
        + f64::from(hour) * 3600.0
        + f64::from(minute) * 60.0
        + second;
    Some((prn, toc))
}

fn coefficients(text: Option<&str>) -> Option<[f64; 4]> {
    let mut values = text?.split_ascii_whitespace();
    Some([
        number(values.next())?,
        number(values.next())?,
        number(values.next())?,
        number(values.next())?,
    ])
}

fn number(input: Option<&str>) -> Option<f64> {
    let input = input?.trim();
    let value: f64 = if input.contains(['D', 'd']) {
        input.replace(['D', 'd'], "E").parse().ok()?
    } else {
        input.parse().ok()?
    };
    value.is_finite().then_some(value)
}

fn fields<const N: usize>(line: &str, offset: usize) -> Option<[f64; N]> {
    let mut values = [0.0; N];
    for (index, value) in values.iter_mut().enumerate() {
        let start = offset + index * 19;
        *value = number(line.get(start..start + 19))?;
    }
    Some(values)
}
