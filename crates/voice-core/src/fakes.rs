use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::model::{Generation, SessionId, WriteClaim};
use crate::ports::{CaptureDevice, Inserter, Recogniser, TranscribeContext};
use crate::reducer::InsertOutcome;

/// Recorded capture activity for tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureEvent {
    Open {
        session_id: SessionId,
        generation: Generation,
        now_ms: u64,
    },
    Close {
        session_id: SessionId,
        generation: Generation,
        now_ms: u64,
    },
    Invalidate {
        session_id: SessionId,
        generation: Generation,
        now_ms: u64,
    },
    Dispose {
        session_id: SessionId,
        now_ms: u64,
    },
}

#[derive(Clone, Default)]
pub struct MemoryCapture {
    events: Arc<Mutex<Vec<CaptureEvent>>>,
}

impl MemoryCapture {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn events(&self) -> Vec<CaptureEvent> {
        self.events.lock().expect("capture log").clone()
    }
}

impl CaptureDevice for MemoryCapture {
    fn open(&mut self, session_id: SessionId, generation: Generation, now_ms: u64) {
        self.events
            .lock()
            .expect("capture log")
            .push(CaptureEvent::Open {
                session_id,
                generation,
                now_ms,
            });
    }

    fn close(&mut self, session_id: SessionId, generation: Generation, now_ms: u64) {
        self.events
            .lock()
            .expect("capture log")
            .push(CaptureEvent::Close {
                session_id,
                generation,
                now_ms,
            });
    }

    fn invalidate(&mut self, session_id: SessionId, generation: Generation, now_ms: u64) {
        self.events
            .lock()
            .expect("capture log")
            .push(CaptureEvent::Invalidate {
                session_id,
                generation,
                now_ms,
            });
    }

    fn dispose(&mut self, session_id: SessionId, now_ms: u64) {
        self.events
            .lock()
            .expect("capture log")
            .push(CaptureEvent::Dispose { session_id, now_ms });
    }
}

#[derive(Clone)]
pub struct MemoryInserter {
    inner: Arc<Mutex<InserterState>>,
}

struct InserterState {
    writes: Vec<WriteClaim>,
    outcome: InsertOutcome,
}

impl Default for MemoryInserter {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(InserterState {
                writes: Vec::new(),
                outcome: InsertOutcome::Written,
            })),
        }
    }
}

impl MemoryInserter {
    pub fn new(outcome: InsertOutcome) -> Self {
        let inserter = Self::default();
        inserter.set_outcome(outcome);
        inserter
    }

    pub fn set_outcome(&self, outcome: InsertOutcome) {
        self.inner.lock().expect("inserter log").outcome = outcome;
    }

    pub fn writes(&self) -> Vec<WriteClaim> {
        self.inner.lock().expect("inserter log").writes.clone()
    }
}

impl Inserter for MemoryInserter {
    fn commit(&mut self, claim: &WriteClaim, _now_ms: u64) -> InsertOutcome {
        let mut state = self.inner.lock().expect("inserter log");
        state.writes.push(claim.clone());
        state.outcome
    }
}

/// Recogniser that returns text when a test publishes it.
#[derive(Clone)]
pub struct ManualRecogniser {
    slot: Arc<(Mutex<Option<String>>, Condvar)>,
}

impl ManualRecogniser {
    pub fn new() -> Self {
        Self {
            slot: Arc::new((Mutex::new(None), Condvar::new())),
        }
    }

    pub fn publish(&self, text: impl Into<String>) {
        let (lock, cv) = &*self.slot;
        *lock.lock().expect("recogniser slot") = Some(text.into());
        cv.notify_one();
    }
}

impl Default for ManualRecogniser {
    fn default() -> Self {
        Self::new()
    }
}

impl Recogniser for ManualRecogniser {
    fn transcribe(&mut self, ctx: &TranscribeContext) -> Option<String> {
        let (lock, cv) = &*self.slot;
        let mut guard = lock.lock().expect("recogniser slot");
        loop {
            if let Some(text) = guard.take() {
                return Some(text);
            }
            if ctx.cancel.is_cancelled() {
                return None;
            }
            let (next, _) = cv
                .wait_timeout(guard, Duration::from_millis(20))
                .expect("recogniser slot");
            guard = next;
        }
    }
}
