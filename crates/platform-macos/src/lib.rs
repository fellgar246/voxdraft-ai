//! macOS shell ports. Policy and IPC stay testable without a desktop session.
//! Native calls live in `native` and fail closed when the OS read fails.

#![deny(unsafe_code)]

mod classify;
mod device;
mod ipc;
mod model;
mod native;
mod probes;
mod settings;
mod shell;
mod shortcut;

pub use classify::{classify_target, FieldFacts};
pub use ipc::{handle_json, window_role};
pub use native::{exit_now, listen_hotkey, set_cancel_hotkey, HotKeyEvent};
pub use probes::{live_snapshot, FailClosedProbes, Probes, PromptState};
pub use shell::DesktopShell;
pub use shortcut::{configure_shortcut, ShortcutBook, ShortcutError, DEFAULT_SHORTCUT};
pub use voice_core::{Access, TargetKind};
