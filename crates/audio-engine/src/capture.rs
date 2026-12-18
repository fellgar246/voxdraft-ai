use crate::resample::{downmix, Resampler};
use crate::{STOP_MS, WARN_MS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushOutcome {
    Queued,
    Warning,
    Review,
    Discarded,
    Stale,
}

/// One utterance. The ring is allocated up front.
pub struct Capture {
    storage: Vec<f32>,
    write_at: usize,
    read_at: usize,
    queued: usize,
    channels: u8,
    expected_index: u64,
    started_ms: u64,
    device_open: bool,
    warned: bool,
    review_required: bool,
    discarded: bool,
    resampler: Resampler,
    samples: Vec<f32>,
}

impl Capture {
    pub fn new(rate: u32, channels: u8, queue_frames: usize, started_ms: u64) -> Self {
        let channels = channels.max(1);
        let capacity = queue_frames
            .saturating_mul(channels as usize)
            .max(channels as usize);
        Self {
            storage: vec![0.0; capacity],
            write_at: 0,
            read_at: 0,
            queued: 0,
            channels,
            expected_index: 0,
            started_ms,
            device_open: true,
            warned: false,
            review_required: false,
            discarded: false,
            resampler: Resampler::new(rate),
            samples: Vec::new(),
        }
    }

    pub fn device_open(&self) -> bool {
        self.device_open
    }

    pub fn warned(&self) -> bool {
        self.warned
    }

    pub fn review_required(&self) -> bool {
        self.review_required
    }

    pub fn discarded(&self) -> bool {
        self.discarded
    }

    pub fn normalised(&self) -> &[f32] {
        &self.samples
    }

    pub fn push(&mut self, index: u64, interleaved: &[f32], now_ms: u64) -> PushOutcome {
        if !self.device_open {
            return PushOutcome::Stale;
        }
        self.observe(now_ms);
        if self.review_required {
            self.drain();
            self.device_open = false;
            return PushOutcome::Review;
        }
        if index != self.expected_index {
            self.discard();
            return PushOutcome::Discarded;
        }
        if interleaved.len() > self.storage.len() - self.queued {
            self.discard();
            return PushOutcome::Discarded;
        }
        let start = self.write_at;
        for (offset, sample) in interleaved.iter().enumerate() {
            let slot = (start + offset) % self.storage.len();
            self.storage[slot] = *sample;
        }
        self.write_at = (start + interleaved.len()) % self.storage.len();
        self.queued += interleaved.len();
        self.expected_index = self.expected_index.saturating_add(1);
        if self.warned {
            PushOutcome::Warning
        } else {
            PushOutcome::Queued
        }
    }

    pub fn drain(&mut self) {
        if self.queued == 0 {
            return;
        }
        let mut interleaved = Vec::with_capacity(self.queued);
        while interleaved.len() < self.queued {
            interleaved.push(self.storage[self.read_at]);
            self.read_at = (self.read_at + 1) % self.storage.len();
        }
        self.queued = 0;
        let mono = downmix(&interleaved, self.channels);
        self.samples.extend(self.resampler.push(&mono));
    }

    pub fn flush(&mut self, cancelled: bool) -> &[f32] {
        if cancelled {
            self.samples.clear();
            self.queued = 0;
            self.device_open = false;
            return &self.samples;
        }
        self.drain();
        self.samples.extend(self.resampler.flush());
        self.device_open = false;
        &self.samples
    }

    pub fn device_changed(&mut self) {
        self.discard();
    }

    fn observe(&mut self, now_ms: u64) {
        let elapsed = now_ms.saturating_sub(self.started_ms);
        if elapsed >= STOP_MS {
            self.review_required = true;
        } else if elapsed >= WARN_MS {
            self.warned = true;
        }
    }

    fn discard(&mut self) {
        self.samples.clear();
        self.queued = 0;
        self.device_open = false;
        self.discarded = true;
        self.review_required = false;
    }
}
