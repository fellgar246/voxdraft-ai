use voice_core::InsertOutcome;

use super::{FocusInspection, InputSink, InputStream, PrivacyPage};
use crate::probes::PromptState;

pub fn microphone_prompt() -> PromptState {
    PromptState::Denied
}

pub fn request_microphone() -> PromptState {
    PromptState::Denied
}

pub fn open_privacy_settings(_page: PrivacyPage) -> bool {
    false
}

pub fn accessibility_prompt() -> PromptState {
    PromptState::Denied
}

pub fn per_app_accessibility() -> bool {
    false
}

pub fn controls_every_app() -> bool {
    false
}

pub fn request_accessibility() -> PromptState {
    PromptState::Denied
}

pub fn inspect_focus(_trusted: bool, _pid: Option<i32>) -> FocusInspection {
    FocusInspection::default()
}

pub fn is_frontmost(_pid: i32) -> bool {
    false
}

pub fn restore_frontmost(_pid: i32) -> bool {
    false
}

pub fn exit_now() -> ! {
    std::process::exit(0)
}

pub fn session_locked() -> bool {
    false
}

pub fn write_pasteboard(_text: &str) -> bool {
    false
}

pub fn insert_text(_pid: i32, _expected: super::FocusIds, _text: &str) -> InsertOutcome {
    InsertOutcome::Refused
}

pub fn start_input(_sink: std::sync::Arc<std::sync::Mutex<InputSink>>) -> Option<InputStream> {
    None
}

pub fn listen_hotkey(_binding: &str, _sink: std::sync::mpsc::Sender<super::HotKeyEvent>) -> bool {
    false
}

pub fn set_cancel_hotkey(_enabled: bool) -> bool {
    false
}
