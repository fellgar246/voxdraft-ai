//! Explicit local model installation and a replaceable recogniser.
//!
//! Weights stay outside the crate. A file is activated only after consent, a
//! pinned digest, and a successful load. Nothing in this crate opens a socket.
//! Cold load, warm decode, peak memory, and release-to-preview time are stored
//! in separate fields. The ten-clip Base versus Small pilot is recorded as
//! pending until those timings are supplied from a device run.

#![forbid(unsafe_code)]

mod digest;
mod install;

pub use digest::sha256;
pub use install::{
    active_file, catalogue_label, InstallError, Installer, Language, LoadError, LocalModel,
    ModelId, Pilot, Pin, Timing,
};

pub fn pilot_pending() -> bool {
    true
}
