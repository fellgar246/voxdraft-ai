use audio_engine::{downmix, Resampler};

use crate::bench::TUNING_CLIPS;
use crate::install::Language;

/// One tuning cue. The reference stays in the private clip directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    pub clip_id: &'static str,
    pub language: Language,
    pub reference: String,
    pub protected: Vec<String>,
}

/// Reads `id<TAB>language<TAB>reference<TAB>protected|terms`, one cue per line.
/// Only tuning IDs are accepted. Errors name the line and never its text.
pub fn parse_cues(text: &str) -> Result<Vec<Cue>, String> {
    let mut cues: Vec<Cue> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').map(str::trim).collect();
        if !(3..=4).contains(&fields.len()) {
            return Err(format!("line {number}: expected three or four fields"));
        }
        let Some(clip_id) = TUNING_CLIPS.into_iter().find(|id| *id == fields[0]) else {
            return Err(format!("line {number}: not a tuning clip"));
        };
        if cues.iter().any(|cue| cue.clip_id == clip_id) {
            return Err(format!("line {number}: duplicate clip"));
        }
        let Some(language) = Language::parse(fields[1]) else {
            return Err(format!("line {number}: unknown language"));
        };
        if fields[2].is_empty() {
            return Err(format!("line {number}: missing reference"));
        }
        let protected = fields
            .get(3)
            .map(|terms| {
                terms
                    .split('|')
                    .map(str::trim)
                    .filter(|term| !term.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        cues.push(Cue {
            clip_id,
            language,
            reference: fields[2].to_string(),
            protected,
        });
    }
    Ok(cues)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WavError {
    NotWav,
    Unsupported,
    Empty,
}

/// Decodes PCM16 or float32 WAV into the 16 kHz mono buffer the recogniser takes.
/// Other rates go through the same resampler as live capture.
pub fn read_wav(bytes: &[u8]) -> Result<Vec<f32>, WavError> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotWav);
    }
    let mut format = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4) as usize;
        let start = at + 8;
        // An interrupted recorder can leave a placeholder size, so stop at the file end.
        let end = start.saturating_add(size).min(bytes.len());
        let body = &bytes[start..end];
        if id == b"fmt " {
            if body.len() < 16 {
                return Err(WavError::NotWav);
            }
            let mut tag = u16_at(body, 0);
            if tag == 0xFFFE && body.len() >= 26 {
                tag = u16_at(body, 24);
            }
            format = Some((tag, u16_at(body, 2), u32_at(body, 4), u16_at(body, 14)));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = format.ok_or(WavError::NotWav)?;
            return decode(body, tag, channels, rate, bits);
        }
        at = end.saturating_add(size % 2);
    }
    Err(WavError::NotWav)
}

fn decode(
    body: &[u8],
    tag: u16,
    channels: u16,
    rate: u32,
    bits: u16,
) -> Result<Vec<f32>, WavError> {
    let channels = u8::try_from(channels).map_err(|_| WavError::Unsupported)?;
    if channels == 0 || rate == 0 {
        return Err(WavError::Unsupported);
    }
    let interleaved: Vec<f32> = match (tag, bits) {
        (1, 16) => body
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
            .collect(),
        (3, 32) => body
            .as_chunks::<4>()
            .0
            .iter()
            .map(|quad| f32::from_le_bytes(*quad))
            .collect(),
        _ => return Err(WavError::Unsupported),
    };
    let mono = downmix(&interleaved, channels);
    let mut resampler = Resampler::new(rate);
    let mut samples = resampler.push(&mono);
    samples.extend(resampler.flush());
    if samples.is_empty() {
        return Err(WavError::Empty);
    }
    Ok(samples)
}

/// Middle value of the repeated runs. An even count takes the lower middle.
pub fn median_ms(values: &[u64]) -> Option<u64> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted.get(sorted.len().checked_sub(1)? / 2).copied()
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
