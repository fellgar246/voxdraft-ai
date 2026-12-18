pub const TARGET_RATE: u32 = 16_000;

/// True when any sample is above the silence floor.
pub fn speech_present(samples: &[f32]) -> bool {
    samples.iter().any(|sample| sample.abs() > 1.0e-4)
}

pub fn downmix(interleaved: &[f32], channels: u8) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let width = channels as usize;
    interleaved
        .chunks(width)
        .map(|frame| frame.iter().sum::<f32>() / width as f32)
        .collect()
}

/// Streaming linear resampler whose length matches the documented integer rule.
#[derive(Debug)]
pub struct Resampler {
    rate: u32,
    produced: u64,
    origin: u64,
    mono: Vec<f32>,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            produced: 0,
            origin: 0,
            mono: Vec::new(),
        }
    }

    pub fn push(&mut self, mono_frames: &[f32]) -> Vec<f32> {
        self.mono.extend_from_slice(mono_frames);
        self.emit(false)
    }

    pub fn flush(&mut self) -> Vec<f32> {
        self.emit(true)
    }

    fn emit(&mut self, flush: bool) -> Vec<f32> {
        let total = self.origin + self.mono.len() as u64;
        let limit = if flush {
            total.saturating_mul(u64::from(TARGET_RATE)) / u64::from(self.rate)
        } else {
            u64::MAX
        };
        let mut out = Vec::new();
        while self.produced < limit {
            let position = self.produced.saturating_mul(u64::from(self.rate));
            let source = position / u64::from(TARGET_RATE);
            let fraction = (position % u64::from(TARGET_RATE)) as f32 / TARGET_RATE as f32;
            if source < self.origin {
                break;
            }
            let local = (source - self.origin) as usize;
            if local >= self.mono.len() {
                break;
            }
            let needs_next = fraction > 0.0;
            if needs_next && local + 1 >= self.mono.len() && !flush {
                break;
            }
            let left = self.mono[local];
            let right = if local + 1 < self.mono.len() {
                self.mono[local + 1]
            } else {
                left
            };
            out.push(left + (right - left) * fraction);
            self.produced += 1;
        }
        self.compact();
        out
    }

    fn compact(&mut self) {
        let position = self.produced.saturating_mul(u64::from(self.rate));
        let source = position / u64::from(TARGET_RATE);
        if source <= self.origin || self.mono.is_empty() {
            return;
        }
        let drop = ((source - self.origin) as usize)
            .saturating_sub(1)
            .min(self.mono.len());
        if drop == 0 {
            return;
        }
        self.mono.drain(..drop);
        self.origin += drop as u64;
    }
}
