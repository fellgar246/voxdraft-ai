//! Bounded capture and 16 kHz mono normalisation.
//!
//! The callback copies interleaved frames into a preallocated ring. It does not
//! allocate, log samples, or call a recogniser. A later drain downmixes and
//! resamples. Output length is `input_frames * 16_000 / input_rate` using
//! integer division. Ten seconds at 44_100 Hz (441_000 frames) and at 48_000 Hz
//! (480_000 frames) both yield exactly 160_000 samples. Any other rate
//! truncates the fractional sample, so the buffer is at most one sample shorter
//! than the real-valued duration.

#![forbid(unsafe_code)]

mod capture;
mod resample;

pub use capture::{Capture, PushOutcome};
pub use resample::{downmix, speech_present, Resampler, TARGET_RATE};

/// Silence never requests a write. Any other buffer can produce one final.
pub fn final_write_count(samples: &[f32]) -> u32 {
    u32::from(speech_present(samples))
}

pub const WARN_MS: u64 = 50_000;
pub const STOP_MS: u64 = 60_000;
/// Two seconds of queued input at the highest pilot rate.
pub const QUEUE_FRAMES: usize = 48_000 * 2;
