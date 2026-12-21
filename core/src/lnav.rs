//! GPS L1 C/A bit synchronization and LNAV subframe decoding.

use std::collections::VecDeque;

const EPOCHS_PER_BIT: usize = 20;
const SYNC_EPOCHS: usize = 400;
const MAX_SYNC_EPOCHS: usize = 4000;
const BITS_PER_WORD: usize = 30;
const BITS_PER_FRAME: usize = 300;
const SECONDS_PER_WEEK: u32 = 604_800;
const PREAMBLE: u8 = 0x8b;
const DATA_MASK: u32 = 0x00ff_ffff;
const WORD_MASK: u32 = 0x3fff_ffff;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedBit {
    pub value: bool,
    pub end_sample: f64,
}

/// Finds 20 ms symbol boundaries from recurring BPSK sign transitions.
/// Buffering startup epochs allows the aligner to replay complete symbols.
#[derive(Default)]
pub struct BitSynchronizer {
    startup: Vec<(f32, f64)>,
    transitions: [f64; 20],
    edge_counts: [usize; 20],
    aligned: bool,
    partial_sum: f64,
    partial_len: usize,
}

impl BitSynchronizer {
    pub fn push(&mut self, prompt_i: f32, end_sample: f64, output: &mut Vec<TimedBit>) {
        if self.aligned {
            self.consume(prompt_i, end_sample, output);
            return;
        }
        if let Some(&(previous, _)) = self.startup.last()
            && previous.is_sign_negative() != prompt_i.is_sign_negative()
        {
            let phase = self.startup.len() % EPOCHS_PER_BIT;
            self.transitions[phase] += f64::from(previous.abs().min(prompt_i.abs()));
            self.edge_counts[phase] += 1;
        }
        self.startup.push((prompt_i, end_sample));
        if self.startup.len() < SYNC_EPOCHS {
            return;
        }

        let mut ranked =
            std::array::from_fn::<_, EPOCHS_PER_BIT, _>(|index| (index, self.transitions[index]));
        ranked.sort_by(|left, right| right.1.total_cmp(&left.1));
        let (best, strength) = ranked[0];
        if self.edge_counts[best] < 4 || strength <= 1.8 * ranked[1].1 {
            if self.startup.len() >= MAX_SYNC_EPOCHS {
                // Keep index modulo 20 invariant while bounding retained data.
                self.startup.drain(..EPOCHS_PER_BIT);
                self.transitions
                    .iter_mut()
                    .for_each(|strength| *strength *= 0.98);
                self.edge_counts
                    .iter_mut()
                    .for_each(|count| *count = (*count).min(4));
            }
            return;
        }

        self.aligned = true;
        let samples = std::mem::take(&mut self.startup);
        for &(i, end) in &samples[best..] {
            self.consume(i, end, output);
        }
    }

    fn consume(&mut self, prompt_i: f32, end_sample: f64, output: &mut Vec<TimedBit>) {
        self.partial_sum += f64::from(prompt_i);
        self.partial_len += 1;
        if self.partial_len == EPOCHS_PER_BIT {
            output.push(TimedBit {
                value: self.partial_sum < 0.0,
                end_sample,
            });
            self.partial_sum = 0.0;
            self.partial_len = 0;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LnavFrame {
    pub id: u8,
    /// Time of week in GPS seconds at the boundary following this subframe.
    pub next_tow_seconds: u32,
    /// Capture sample of that boundary.
    pub end_sample: f64,
    /// The ten parity-checked, dewhitened 24-bit data words.
    pub words: [u32; 10],
}

impl LnavFrame {
    pub fn start_tow_seconds(&self) -> u32 {
        (self.next_tow_seconds + SECONDS_PER_WEEK - 6) % SECONDS_PER_WEEK
    }
}

#[derive(Default)]
pub struct LnavDecoder {
    window: VecDeque<TimedBit>,
}

impl LnavDecoder {
    /// Find a valid preamble and verify every word against the previous word's
    /// D29 and D30 bits. Try both Costas carrier polarity hypotheses.
    pub fn push(&mut self, bit: TimedBit) -> Option<LnavFrame> {
        self.window.push_back(bit);
        if self.window.len() < BITS_PER_FRAME {
            return None;
        }
        let preamble = self
            .window
            .iter()
            .take(8)
            .fold(0u8, |word, bit| (word << 1) | u8::from(bit.value));
        let frame = if preamble == PREAMBLE || preamble == !PREAMBLE {
            self.decode(bit.end_sample)
        } else {
            None
        };
        if frame.is_some() {
            self.window.clear();
        } else {
            self.window.pop_front();
        }
        frame
    }

    fn decode(&self, end_sample: f64) -> Option<LnavFrame> {
        let mut raw = [0u32; 10];
        for (index, bit) in self.window.iter().enumerate() {
            let word = &mut raw[index / BITS_PER_WORD];
            *word = (*word << 1) | u32::from(bit.value);
        }
        for complement in [0, WORD_MASK] {
            for initial_parity in 0..4 {
                let mut prior = initial_parity;
                let mut words = [0; 10];
                let mut valid = true;
                for (&raw, data) in raw.iter().zip(&mut words) {
                    let received = raw ^ complement;
                    let Some(decoded) = decode_lnav_word(received, prior) else {
                        valid = false;
                        break;
                    };
                    *data = decoded;
                    prior = (received & 3) as u8;
                }
                if !valid || words[0] >> 16 != u32::from(PREAMBLE) {
                    continue;
                }
                let next_tow_seconds = (words[1] >> 7) * 6;
                let id = ((words[1] >> 2) & 7) as u8;
                if next_tow_seconds < SECONDS_PER_WEEK && (1..=5).contains(&id) {
                    return Some(LnavFrame {
                        id,
                        next_tow_seconds,
                        end_sample,
                        words,
                    });
                }
            }
        }
        None
    }
}

const fn mask(positions: &[u8]) -> u32 {
    let mut result = 0;
    let mut index = 0;
    while index < positions.len() {
        result |= 1 << (24 - positions[index]);
        index += 1;
    }
    result
}

// IS-GPS-200N Table 20-XIV. D29/D30 from the preceding word occupy bits 1/0.
const LNAV_PARITY: [(u32, u8); 6] = [
    (
        mask(&[1, 2, 3, 5, 6, 10, 11, 12, 13, 14, 17, 18, 20, 23]),
        1,
    ),
    (
        mask(&[2, 3, 4, 6, 7, 11, 12, 13, 14, 15, 18, 19, 21, 24]),
        0,
    ),
    (mask(&[1, 3, 4, 5, 7, 8, 12, 13, 14, 15, 16, 19, 20, 22]), 1),
    (mask(&[2, 4, 5, 6, 8, 9, 13, 14, 15, 16, 17, 20, 21, 23]), 0),
    (
        mask(&[1, 3, 5, 6, 7, 9, 10, 14, 15, 16, 17, 18, 21, 22, 24]),
        0,
    ),
    (mask(&[3, 5, 6, 8, 9, 10, 11, 13, 15, 19, 22, 23, 24]), 1),
];

pub fn decode_lnav_word(received: u32, prior_parity: u8) -> Option<u32> {
    if received > WORD_MASK || prior_parity > 3 {
        return None;
    }
    let inversion = if prior_parity & 1 == 1 { DATA_MASK } else { 0 };
    let data = (received >> 6) ^ inversion;
    (received & 63 == parity_for(data, prior_parity)).then_some(data)
}

fn parity_for(data: u32, prior_parity: u8) -> u32 {
    let mut expected = 0;
    for (mask, previous_bit) in LNAV_PARITY {
        let parity = ((data & mask).count_ones() ^ u32::from(prior_parity >> previous_bit)) & 1;
        expected = (expected << 1) | parity;
    }
    expected
}

/// Expand the broadcast ten-bit week to the nearest week in an explicit era.
pub fn resolve_gps_week(week: u16, reference_week: i32) -> Option<i32> {
    if week >= 1024 || reference_week < 0 {
        return None;
    }
    let week = i64::from(week);
    let era = (i64::from(reference_week) - week + 512)
        .div_euclid(1024)
        .max(0);
    i32::try_from(week + era * 1024).ok()
}

/// Decode navigation data for one tracked PRN. Short lock-indicator dips
/// retain continuity so that the parity check can decide whether to use a frame.
#[derive(Default)]
pub struct NavigationChannel {
    bit_sync: BitSynchronizer,
    framing: LnavDecoder,
    bits: Vec<TimedBit>,
    active: bool,
    unlocked_epochs: u16,
}

impl NavigationChannel {
    pub fn push(&mut self, epoch: &crate::TrackingEpoch) -> Option<LnavFrame> {
        if epoch.locked {
            self.active = true;
            self.unlocked_epochs = 0;
        } else if self.active {
            self.unlocked_epochs += 1;
            if self.unlocked_epochs >= 40 {
                *self = Self::default();
            }
        }
        if !self.active {
            return None;
        }

        self.bit_sync
            .push(epoch.prompt[0], epoch.end_sample, &mut self.bits);
        let mut frame = None;
        for bit in self.bits.drain(..) {
            frame = self.framing.push(bit).or(frame);
        }
        frame
    }
}

/// Build an LNAV word for an offline receiver fixture.
pub fn encode_lnav_word(data: u32, prior_parity: u8) -> u32 {
    let data = data & DATA_MASK;
    let inversion = if prior_parity & 1 == 1 { DATA_MASK } else { 0 };
    ((data ^ inversion) << 6) | parity_for(data, prior_parity & 3)
}
