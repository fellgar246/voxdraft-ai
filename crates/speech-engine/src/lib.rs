//! Explicit local model installation and a replaceable recogniser.
//!
//! Weights stay outside the crate. Published Base and Small digests are pinned.
//! A file is activated only after consent, a pinned digest, and a successful
//! load. Nothing in this crate opens a socket. The whisper.cpp adapter is
//! compiled only with the `whisper` feature. Cold load, warm decode, peak
//! memory, and release-to-preview time are stored in separate fields. The
//! ten-clip Base versus Small pilot is recorded as pending until those timings
//! are supplied from a device run.

#![forbid(unsafe_code)]

mod digest;
mod install;
mod pins;
#[cfg(feature = "whisper")]
mod whisper;

pub use digest::sha256;
pub use install::{
    active_file, catalogue_label, InstallError, Installer, Language, LoadError, LocalModel,
    ModelId, Pilot, Pin, Timing,
};
pub use pins::{digest_hex, published_pins, source_file, source_url, BASE_BYTES, SMALL_BYTES};
#[cfg(feature = "whisper")]
pub use whisper::WhisperRuntime;

pub fn pilot_pending() -> bool {
    true
}
