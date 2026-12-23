use std::sync::{Arc, Mutex};

use voice_core::{CaptureDevice, Generation, InsertOutcome, Inserter, SessionId, WriteClaim};

use crate::model::SampleSlot;
use crate::native::{self, FocusIds, InputSink, InputStream};

/// Production capture. Tests leave hardware closed and only count authorised opens.
#[derive(Clone)]
pub struct DeviceCapture {
    inner: Arc<Mutex<DeviceState>>,
}

struct DeviceState {
    granted: bool,
    hardware: bool,
    opens: usize,
    failed: bool,
    discarded: bool,
    sink: Arc<Mutex<InputSink>>,
    stream: Option<InputStream>,
    samples: SampleSlot,
}

impl DeviceCapture {
    pub fn production(samples: SampleSlot) -> Self {
        Self::new(false, cfg!(target_os = "macos"), samples)
    }

    pub fn new(granted: bool, hardware: bool, samples: SampleSlot) -> Self {
        Self {
            inner: Arc::new(Mutex::new(DeviceState {
                granted,
                hardware,
                opens: 0,
                failed: false,
                discarded: false,
                sink: Arc::new(Mutex::new(InputSink::new(48_000, 1))),
                stream: None,
                samples,
            })),
        }
    }

    pub fn set_granted(&self, granted: bool) {
        if let Ok(mut state) = self.inner.lock() {
            state.granted = granted;
        }
    }

    pub fn opens(&self) -> usize {
        self.inner.lock().map(|state| state.opens).unwrap_or(0)
    }

    pub fn failed(&self) -> bool {
        self.inner.lock().map(|state| state.failed).unwrap_or(true)
    }

    pub fn discarded(&self) -> bool {
        self.inner
            .lock()
            .map(|state| state.discarded)
            .unwrap_or(false)
    }

    fn close_stream(state: &mut DeviceState) {
        state.stream = None;
        if let Ok(mut sink) = state.sink.lock() {
            if sink.overflow {
                state.samples.store(Vec::new());
                state.discarded = true;
            } else {
                state
                    .samples
                    .store(normalise(&sink.frames, sink.rate, sink.channels));
                state.discarded = false;
            }
            sink.frames.clear();
            sink.overflow = false;
            sink.next_index = 0;
        }
    }
}

impl CaptureDevice for DeviceCapture {
    fn open(&mut self, _session_id: SessionId, _generation: Generation, _now_ms: u64) {
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        if !state.granted {
            return;
        }
        state.opens = state.opens.saturating_add(1);
        state.failed = false;
        state.discarded = false;
        if !state.hardware {
            return;
        }
        let sink = Arc::clone(&state.sink);
        if let Ok(mut guard) = sink.lock() {
            *guard = InputSink::new(guard.rate, guard.channels);
        }
        match native::start_input(sink) {
            Some(stream) => state.stream = Some(stream),
            None => {
                state.failed = true;
                state.opens = state.opens.saturating_sub(1);
            }
        }
    }

    fn close(&mut self, _session_id: SessionId, _generation: Generation, _now_ms: u64) {
        if let Ok(mut state) = self.inner.lock() {
            Self::close_stream(&mut state);
        }
    }

    fn invalidate(&mut self, session_id: SessionId, generation: Generation, now_ms: u64) {
        self.close(session_id, generation, now_ms);
        if let Ok(mut state) = self.inner.lock() {
            state.failed = true;
        }
    }

    fn dispose(&mut self, session_id: SessionId, now_ms: u64) {
        self.close(session_id, Generation::new(0), now_ms);
    }
}

/// Shared slot filled by the shell immediately before a claimed write.
#[derive(Clone, Default)]
pub struct InsertJob {
    inner: Arc<Mutex<InsertState>>,
}

#[derive(Default)]
struct InsertState {
    text: Option<String>,
    focus: FocusIds,
    live: bool,
}

impl InsertJob {
    pub fn production() -> Self {
        Self {
            inner: Arc::new(Mutex::new(InsertState {
                live: true,
                ..InsertState::default()
            })),
        }
    }

    pub fn prepare(&self, text: String, focus: FocusIds) {
        if let Ok(mut state) = self.inner.lock() {
            state.text = Some(text);
            state.focus = focus;
        }
    }
}

pub struct NativeInserter {
    job: InsertJob,
}

impl NativeInserter {
    pub fn new(job: InsertJob) -> Self {
        Self { job }
    }
}

impl Inserter for NativeInserter {
    fn commit(&mut self, _claim: &WriteClaim, _now_ms: u64) -> InsertOutcome {
        let Ok(mut state) = self.job.inner.lock() else {
            return InsertOutcome::Unknown;
        };
        let Some(text) = state.text.take() else {
            return InsertOutcome::Refused;
        };
        if !state.live {
            return InsertOutcome::Refused;
        }
        native::insert_text(state.focus, &text)
    }
}

fn normalise(frames: &[f32], rate: u32, channels: u8) -> Vec<f32> {
    let mono = audio_engine::downmix(frames, channels);
    let mut resampler = audio_engine::Resampler::new(rate.max(1));
    let mut samples = resampler.push(&mono);
    samples.extend(resampler.flush());
    samples
}

#[cfg(test)]
mod tests {
    use super::*;
    use voice_core::CaptureDevice;

    #[test]
    fn denied_microphone_does_not_open_the_device() {
        let mut capture = DeviceCapture::new(false, false, SampleSlot::default());
        capture.open(SessionId::new(1), Generation::new(1), 0);
        assert_eq!(capture.opens(), 0);
        capture.set_granted(true);
        capture.open(SessionId::new(1), Generation::new(1), 0);
        assert_eq!(capture.opens(), 1);
        capture.close(SessionId::new(1), Generation::new(1), 1);
    }
}
