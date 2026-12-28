//! Explicit local model installation and a replaceable recogniser.
//!
//! Weights stay outside the crate. Published Base and Small digests are pinned.
//! A file is activated only after consent, a pinned digest, and a successful
//! load. Nothing in this crate opens a socket. The whisper.cpp adapter is
//! compiled only with the `whisper` feature. Cold load, warm decode, peak
//! memory, and release-to-preview time are stored in separate fields. Raw WER
//! and technical accuracy can be scored from frozen pairs. The ten-clip Base
//! versus Small pilot stays pending until those timings come from a device run,
//! and that smoke run never counts as acceptance. A WER or technical pass stays
//! refused until the 100-clip acceptance set is recorded.

#![forbid(unsafe_code)]

mod bench;
mod digest;
mod install;
mod pilot;
mod pins;
mod score;
#[cfg(feature = "whisper")]
mod whisper;

pub use bench::{
    accumulate, choose, close_timing_pending, evidence_line, latency_pass, record_timing,
    score_clip, speech_quality_pending, technical_pass, wer_pass, BenchReport, ClipScore,
    ModelChoice, ModelScore, ACCEPTANCE_CLIPS, TECHNICAL_OCCURRENCES, TUNING_CLIPS,
};
pub use digest::sha256;
pub use install::{
    active_file, catalogue_label, InstallError, Installer, Language, LoadError, LocalModel,
    ModelId, Pilot, Pin, Timing,
};
pub use pilot::{median_ms, parse_cues, read_wav, Cue, WavError};
pub use pins::{digest_hex, published_pins, source_file, source_url, BASE_BYTES, SMALL_BYTES};
pub use score::{spoken_transcript, technical_hits, wer_ratio, word_error};
#[cfg(feature = "whisper")]
pub use whisper::WhisperRuntime;

pub fn pilot_pending() -> bool {
    true
}
