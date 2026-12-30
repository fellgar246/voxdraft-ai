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
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub role: Option<String>,
    pub subrole: Option<String>,
    pub selected_len: Option<u64>,
    pub editable: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyPage {
    Microphone,
    Accessibility,
}

pub fn microphone_prompt() -> PromptState {
    sys::microphone_prompt()
}

pub fn request_microphone() -> PromptState {
    sys::request_microphone()
}

pub fn open_privacy_settings(page: PrivacyPage) -> bool {
    sys::open_privacy_settings(page)
}

pub fn accessibility_prompt() -> PromptState {
    sys::accessibility_prompt()
}

pub fn per_app_accessibility() -> bool {
    sys::per_app_accessibility()
}

pub fn controls_every_app() -> bool {
    sys::controls_every_app()
}

pub fn request_accessibility() -> PromptState {
    sys::request_accessibility()
}

pub fn inspect_focus(trusted: bool, pid: Option<i32>) -> FocusInspection {
    sys::inspect_focus(trusted, pid)
}

pub fn is_frontmost(pid: i32) -> bool {
    sys::is_frontmost(pid)
}

pub fn restore_frontmost(pid: i32) -> bool {
    sys::restore_frontmost(pid)
}

pub fn exit_now() -> ! {
    sys::exit_now()
}

pub fn session_locked() -> bool {
    sys::session_locked()
}

pub fn write_pasteboard(text: &str) -> bool {
    sys::write_pasteboard(text)
}

pub fn insert_text(pid: i32, expected: FocusIds, text: &str) -> voice_core::InsertOutcome {
    sys::insert_text(pid, expected, text)
}

pub fn start_input(sink: std::sync::Arc<std::sync::Mutex<InputSink>>) -> Option<InputStream> {
    sys::start_input(sink)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotKeyEvent {
    Pressed,
    Released,
    Cancelled,
}

pub fn listen_hotkey(binding: &str, sink: std::sync::mpsc::Sender<HotKeyEvent>) -> bool {
    sys::listen_hotkey(binding, sink)
}

pub fn set_cancel_hotkey(enabled: bool) -> bool {
    sys::set_cancel_hotkey(enabled)
}

/// Interleaved samples kept for one utterance at the device rate.
/// `QUEUE_FRAMES` is the live drain queue, not the utterance cap.
pub fn utterance_limit(rate: u32, channels: u8) -> usize {
    let seconds = (audio_engine::STOP_MS / 1_000) as usize;
    (rate.max(1) as usize)
        .saturating_mul(channels.max(1) as usize)
        .saturating_mul(seconds.max(1))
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
        let mut sink = Self {
            rate: 1,
            channels: 1,
            next_index: 0,
            frames: Vec::new(),
            overflow: false,
            limit: 0,
        };
        sink.configure(rate, channels);
        sink
    }

    pub fn configure(&mut self, rate: u32, channels: u8) {
        self.rate = rate.max(1);
        self.channels = channels.max(1);
        self.limit = utterance_limit(self.rate, self.channels);
        if self.frames.capacity() < self.limit {
            self.frames
                .reserve(self.limit.saturating_sub(self.frames.len()));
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

    pub fn push_i16(&mut self, interleaved: &[i16]) {
        if self.overflow {
            return;
        }
        if self.frames.len().saturating_add(interleaved.len()) > self.limit {
            self.overflow = true;
            self.frames.clear();
            return;
        }
        self.frames
            .extend(interleaved.iter().map(|sample| *sample as f32 / 32768.0));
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

#[cfg(test)]
mod tests {
    use super::{utterance_limit, InputSink};
    use audio_engine::QUEUE_FRAMES;

    #[test]
    fn a_short_sentence_fits_in_the_utterance_buffer() {
        let mut sink = InputSink::new(48_000, 1);
        assert!(sink.limit > QUEUE_FRAMES);
        assert_eq!(sink.limit, utterance_limit(48_000, 1));
        sink.push(&vec![0.2; 48_000 * 3]);
        assert!(!sink.overflow);
        assert_eq!(sink.frames.len(), 48_000 * 3);
    }

    #[test]
    fn more_than_sixty_seconds_discards_the_utterance() {
        let mut sink = InputSink::new(16_000, 1);
        sink.push(&vec![0.2; sink.limit]);
        assert!(!sink.overflow);
        sink.push(&[0.2]);
        assert!(sink.overflow);
        assert!(sink.frames.is_empty());
    }
}
