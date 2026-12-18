//! Portable dictation session core.
//!
//! This crate owns session ordering and effect claims. Desktop shells, cloud
//! providers, and speech runtimes stay behind the ports in [`ports`].

#![forbid(unsafe_code)]

mod clock;
mod coordinator;
mod delivery;
mod fakes;
mod gate;
mod model;
mod ports;
mod reducer;

pub use clock::{Clock, FakeClock, SystemClock};
pub use coordinator::Coordinator;
pub use delivery::{
    delivery_after_recheck, Delivery, FocusSnapshot, REVIEW_EXPIRE_MS, REVIEW_WARN_MS,
};
pub use fakes::{CaptureEvent, ManualRecogniser, MemoryCapture, MemoryInserter};
pub use gate::{
    authorise_start, Access, LocalMode, StartBlock, StartGate, StartIntent, TargetKind,
};
pub use model::{Generation, Phase, Revision, Session, SessionId, WriteClaim, PROTOCOL_VERSION};
pub use ports::{CancelToken, CaptureDevice, Inserter, Recogniser, TranscribeContext};
pub use reducer::{
    reduce, CommandKind, CommandOutput, CoreState, DomainCommand, DomainEvent, Effect,
    FinalTranscript, InsertOutcome, Outcome, RejectCode, WindowRole,
};
