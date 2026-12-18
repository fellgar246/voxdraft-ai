use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::model::{Generation, SessionId, WriteClaim};
use crate::reducer::InsertOutcome;

/// Stop signal for the worker thread. Session cancellation does not set it.
/// Dropping the coordinator does, so a blocked recogniser can return.
#[derive(Clone, Debug)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub(crate) fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub(crate) fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }
}

/// Context passed to a recogniser running on the worker thread.
pub struct TranscribeContext {
    pub session_id: SessionId,
    pub generation: Generation,
    pub cancel: CancelToken,
    /// Explicit dictation language, `es` or `en`.
    pub language: String,
}

/// Capture device port. Implementations must not re-enter the coordinator.
pub trait CaptureDevice: Send {
    fn open(&mut self, session_id: SessionId, generation: Generation, now_ms: u64);
    fn close(&mut self, session_id: SessionId, generation: Generation, now_ms: u64);
    fn invalidate(&mut self, session_id: SessionId, generation: Generation, now_ms: u64);
    fn dispose(&mut self, session_id: SessionId, now_ms: u64);
}

/// Insertion port. The coordinator calls this only with a claim already stored
/// on the session.
pub trait Inserter: Send {
    fn commit(&mut self, claim: &WriteClaim, now_ms: u64) -> InsertOutcome;
}

/// Speech recogniser. Portable tests supply a fake. The crate does not load models.
pub trait Recogniser: Send {
    fn transcribe(&mut self, ctx: &TranscribeContext) -> Option<String>;
}
