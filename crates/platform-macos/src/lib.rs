//! macOS shell ports. Native probes fail closed. Policy and IPC are pure and
//! run in CI without a desktop session.

#![forbid(unsafe_code)]

mod ipc;
mod probes;
mod shell;
mod shortcut;

pub use ipc::{handle_json, window_role};
pub use probes::{FailClosedProbes, Probes};
pub use shell::DesktopShell;
pub use shortcut::{configure_shortcut, ShortcutBook, ShortcutError};
pub use voice_core::{Access, TargetKind};
