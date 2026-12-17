use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds observed by the coordinator. The reducer receives the value
/// and does not read the wall clock itself.
pub trait Clock {
    fn now_ms(&self) -> u64;
}

/// Clock whose time changes only when a test advances it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeClock {
    now_ms: u64,
}

impl FakeClock {
    pub fn new(now_ms: u64) -> Self {
        Self { now_ms }
    }

    pub fn advance(&mut self, delta_ms: u64) {
        self.now_ms = self.now_ms.saturating_add(delta_ms);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now_ms
    }
}

/// Wall clock used by a desktop shell. Tests use [`FakeClock`] instead.
#[derive(Clone, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_clock_advances_only_when_asked() {
        let mut clock = FakeClock::new(5_000);
        assert_eq!(clock.now_ms(), 5_000);
        clock.advance(250);
        assert_eq!(clock.now_ms(), 5_250);
    }

    #[test]
    fn system_clock_is_not_the_fixture_epoch() {
        assert!(SystemClock.now_ms() > 1_000_000_000);
    }
}
