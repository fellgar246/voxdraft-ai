//! Native macOS calls. Non-macOS builds stay fail-closed.

use crate::probes::PromptState;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod stub;

#[cfg(target_os = "macos")]
use macos as sys;
#[cfg(not(target_os = "macos"))]
use stub as sys;

/// Opaque field identity. No text is stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusIds {
    pub window: u64,
    pub field: u64,
}

#[derive(Clone, Debug, Default)]
pub struct FocusInspection {
    pub ids: FocusIds,
    pub bundle_id: Option<String>,
    pub role: Option<String>,
    pub subrole: Option<String>,
    pub selected_len: Option<u64>,
    pub editable: Option<bool>,
}

pub fn microphone_prompt() -> PromptState {
    sys::microphone_prompt()
}

pub fn request_microphone() -> PromptState {
    sys::request_microphone()
}

pub fn accessibility_prompt() -> PromptState {
    sys::accessibility_prompt()
}

pub fn request_accessibility() -> PromptState {
    sys::request_accessibility()
}

pub fn inspect_focus(trusted: bool) -> FocusInspection {
    sys::inspect_focus(trusted)
}

pub fn write_pasteboard(text: &str) -> bool {
    sys::write_pasteboard(text)
}

pub fn insert_text(expected: FocusIds, text: &str) -> voice_core::InsertOutcome {
    sys::insert_text(expected, text)
}

pub fn start_input(sink: std::sync::Arc<std::sync::Mutex<InputSink>>) -> Option<InputStream> {
    sys::start_input(sink)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotKeyEvent {
    Pressed,
    Released,
}

pub fn listen_hotkey(binding: &str, sink: std::sync::mpsc::Sender<HotKeyEvent>) -> bool {
    sys::listen_hotkey(binding, sink)
}

/// Bounded callback sink. The audio thread copies samples and does not log them.
pub struct InputSink {
    pub rate: u32,
    pub channels: u8,
    pub next_index: u64,
    pub frames: Vec<f32>,
    pub overflow: bool,
    pub limit: usize,
}

impl InputSink {
    pub fn new(rate: u32, channels: u8) -> Self {
        let channels = channels.max(1);
        Self {
            rate,
            channels,
            next_index: 0,
            frames: Vec::new(),
            overflow: false,
            limit: audio_engine::QUEUE_FRAMES.saturating_mul(channels as usize),
        }
    }

    pub fn push(&mut self, interleaved: &[f32]) {
        if self.overflow {
            return;
        }
        if self.frames.len().saturating_add(interleaved.len()) > self.limit {
            self.overflow = true;
            self.frames.clear();
            return;
        }
        self.frames.extend_from_slice(interleaved);
        self.next_index = self.next_index.saturating_add(1);
    }
}

pub struct InputStream {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl InputStream {
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            stop: Some(Box::new(stop)),
        }
    }
}

impl Drop for InputStream {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}
