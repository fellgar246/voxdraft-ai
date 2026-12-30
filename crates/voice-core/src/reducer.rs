use std::collections::BTreeMap;

use crate::delivery::{
    delivery_after_recheck, Delivery, FocusSnapshot, REVIEW_EXPIRE_MS, REVIEW_WARN_MS,
};
use crate::gate::{authorise_start, LocalMode, StartBlock, StartGate, StartIntent};
use crate::model::{Generation, Phase, Revision, Session, SessionId, WriteClaim, PROTOCOL_VERSION};

/// Trusted window identity supplied by native code.
///
/// The role carried inside a renderer payload is [`DomainCommand::claimed_role`]
/// and is never consulted for authorisation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowRole {
    Main,
    Overlay,
    Review,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    ReadReview,
}

impl CommandKind {
    fn allowed_role(self) -> WindowRole {
        match self {
            CommandKind::ReadReview => WindowRole::Review,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainCommand {
    pub version: u32,
    pub request_id: String,
    pub session_id: Option<SessionId>,
    pub expected_revision: Option<Revision>,
    pub native_caller: WindowRole,
    pub claimed_role: WindowRole,
    pub kind: CommandKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinalTranscript {
    pub session_id: SessionId,
    pub generation: Generation,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertOutcome {
    Written,
    Refused,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomainEvent {
    KeyDown {
        new_session_id: SessionId,
    },
    RequestStart {
        new_session_id: SessionId,
        intent: StartIntent,
        gate: StartGate,
    },
    Release,
    Cancel,
    Final(FinalTranscript),
    Command(DomainCommand),
    ConfirmWrite,
    BindFocus(FocusSnapshot),
    RecheckFocus(FocusSnapshot),
    ExplicitCopy,
    Lock,
    /// The person typed, clicked, or scrolled in Review.
    KeepReview,
    ExpireReview,
    WriteSettled {
        outcome: InsertOutcome,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    OpenCapture {
        session_id: SessionId,
        generation: Generation,
    },
    CloseCapture {
        session_id: SessionId,
        generation: Generation,
    },
    StartDecode {
        session_id: SessionId,
        generation: Generation,
    },
    Invalidate {
        session_id: SessionId,
        generation: Generation,
    },
    Dispose {
        session_id: SessionId,
    },
    CommitWrite {
        claim: WriteClaim,
    },
    CopyText {
        text: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectCode {
    InvalidPayload,
    RevisionConflict,
    StaleSession,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutput {
    Empty,
    Denied,
    Rejected(RejectCode),
    StartBlocked { reason: StartBlock },
    Review { original: String },
    CopyOnly,
    Discarded,
}

impl CommandOutput {
    /// Transcript text disclosed to the caller, if this output is allowed to carry it.
    pub fn disclosed_text(&self) -> Option<&str> {
        match self {
            CommandOutput::Review { original } => Some(original.as_str()),
            CommandOutput::Empty
            | CommandOutput::Denied
            | CommandOutput::Rejected(_)
            | CommandOutput::StartBlocked { .. }
            | CommandOutput::CopyOnly
            | CommandOutput::Discarded => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreState {
    session: Option<Session>,
    results: BTreeMap<String, CommandOutput>,
}

impl CoreState {
    pub fn new() -> Self {
        Self {
            session: None,
            results: BTreeMap::new(),
        }
    }

    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }
}

impl Default for CoreState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub state: CoreState,
    pub effects: Vec<Effect>,
    pub output: CommandOutput,
}

/// Pure session transition. `now_ms` comes from an injected clock.
pub fn reduce(state: &CoreState, event: &DomainEvent, now_ms: u64) -> Outcome {
    match event {
        DomainEvent::KeyDown { new_session_id } => {
            open_session(state, *new_session_id, now_ms, false)
        }
        DomainEvent::RequestStart {
            new_session_id,
            intent,
            gate,
        } => request_start(state, *new_session_id, *intent, *gate, now_ms),
        DomainEvent::Release => release(state, now_ms),
        DomainEvent::Cancel => cancel(state),
        DomainEvent::Final(transcript) => accept_final(state, transcript, now_ms),
        DomainEvent::Command(command) => command_result(state, command),
        DomainEvent::ConfirmWrite => confirm_write(state, now_ms),
        DomainEvent::BindFocus(snapshot) => bind_focus(state, *snapshot, now_ms),
        DomainEvent::RecheckFocus(snapshot) => recheck_focus(state, *snapshot, now_ms),
        DomainEvent::ExplicitCopy => explicit_copy(state),
        DomainEvent::Lock => lock_session(state),
        DomainEvent::KeepReview => keep_review(state, now_ms),
        DomainEvent::ExpireReview => expire_review(state, now_ms),
        DomainEvent::WriteSettled { outcome } => settle_write(state, *outcome, now_ms),
    }
}

fn unchanged(state: &CoreState) -> Outcome {
    Outcome {
        state: state.clone(),
        effects: Vec::new(),
        output: CommandOutput::Empty,
    }
}

fn request_start(
    state: &CoreState,
    new_session_id: SessionId,
    intent: StartIntent,
    gate: StartGate,
    now_ms: u64,
) -> Outcome {
    if state.session.is_some() {
        return unchanged(state);
    }
    match authorise_start(intent, gate) {
        Ok(LocalMode::Standard) => open_session(state, new_session_id, now_ms, false),
        Ok(LocalMode::Forced) => open_session(state, new_session_id, now_ms, true),
        Err(reason) => Outcome {
            state: state.clone(),
            effects: Vec::new(),
            output: CommandOutput::StartBlocked { reason },
        },
    }
}

fn open_session(
    state: &CoreState,
    new_session_id: SessionId,
    now_ms: u64,
    local_only: bool,
) -> Outcome {
    if state.session.is_some() {
        return unchanged(state);
    }
    let session = Session::start(new_session_id, now_ms, local_only);
    let effect = Effect::OpenCapture {
        session_id: session.id,
        generation: session.generation,
    };
    Outcome {
        state: CoreState {
            session: Some(session),
            results: state.results.clone(),
        },
        effects: vec![effect],
        output: CommandOutput::Empty,
    }
}

fn release(state: &CoreState, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if session.phase != Phase::Recording {
        return unchanged(state);
    }
    let mut session = session.clone();
    let capture_generation = session.generation;
    session.generation = session.generation.next();
    session.revision = session.revision.next();
    session.phase = Phase::Decoding;
    session.updated_ms = now_ms;
    session.capture_open = false;
    let session_id = session.id;
    let decode_generation = session.generation;
    Outcome {
        state: CoreState {
            session: Some(session),
            results: state.results.clone(),
        },
        effects: vec![
            Effect::CloseCapture {
                session_id,
                generation: capture_generation,
            },
            Effect::StartDecode {
                session_id,
                generation: decode_generation,
            },
        ],
        output: CommandOutput::Empty,
    }
}

fn cancel(state: &CoreState) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if !session.phase.is_pre_commit() {
        return unchanged(state);
    }
    let mut effects = Vec::new();
    if session.capture_open {
        effects.push(Effect::CloseCapture {
            session_id: session.id,
            generation: session.generation,
        });
    }
    effects.push(Effect::Invalidate {
        session_id: session.id,
        generation: session.generation,
    });
    effects.push(Effect::Dispose {
        session_id: session.id,
    });
    Outcome {
        state: CoreState::new(),
        effects,
        output: CommandOutput::Empty,
    }
}

fn accept_final(state: &CoreState, transcript: &FinalTranscript, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if transcript.session_id != session.id || transcript.generation != session.generation {
        return unchanged(state);
    }
    if session.phase != Phase::Decoding || session.accepted_final.is_some() {
        return unchanged(state);
    }
    let trimmed = transcript.text.trim();
    if trimmed.is_empty() {
        return Outcome {
            state: CoreState::new(),
            effects: vec![
                Effect::Invalidate {
                    session_id: session.id,
                    generation: session.generation,
                },
                Effect::Dispose {
                    session_id: session.id,
                },
            ],
            output: CommandOutput::Empty,
        };
    }
    let mut session = session.clone();
    session.accepted_final = Some(trimmed.to_string());
    session.phase = Phase::Reviewing;
    session.revision = session.revision.next();
    session.updated_ms = now_ms;
    Outcome {
        state: CoreState {
            session: Some(session),
            results: state.results.clone(),
        },
        effects: Vec::new(),
        output: CommandOutput::Empty,
    }
}

fn confirm_write(state: &CoreState, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if session.write_blocked || session.copy_only || session.phase == Phase::Committing {
        return unchanged(state);
    }
    if session.phase != Phase::Reviewing || session.accepted_final.is_none() {
        return unchanged(state);
    }
    let claim = WriteClaim::new(session.id, session.generation);
    let mut session = session.clone();
    session.write_claim = Some(claim.clone());
    session.phase = Phase::Committing;
    session.revision = session.revision.next();
    session.updated_ms = now_ms;
    Outcome {
        state: CoreState {
            session: Some(session),
            results: state.results.clone(),
        },
        effects: vec![Effect::CommitWrite { claim }],
        output: CommandOutput::Empty,
    }
}

fn settle_write(state: &CoreState, outcome: InsertOutcome, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if session.phase != Phase::Committing {
        return unchanged(state);
    }
    match outcome {
        InsertOutcome::Written => Outcome {
            state: CoreState::new(),
            effects: vec![
                Effect::Invalidate {
                    session_id: session.id,
                    generation: session.generation,
                },
                Effect::Dispose {
                    session_id: session.id,
                },
            ],
            output: CommandOutput::Empty,
        },
        InsertOutcome::Refused | InsertOutcome::Unknown => {
            let mut session = session.clone();
            session.phase = Phase::Reviewing;
            session.write_blocked = true;
            session.revision = session.revision.next();
            session.updated_ms = now_ms;
            Outcome {
                state: CoreState {
                    session: Some(session),
                    results: state.results.clone(),
                },
                effects: Vec::new(),
                output: CommandOutput::Empty,
            }
        }
    }
}

fn bind_focus(state: &CoreState, snapshot: FocusSnapshot, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if !session.phase.is_pre_commit() {
        return unchanged(state);
    }
    let mut session = session.clone();
    session.copy_only = delivery_after_recheck(snapshot, snapshot) != Delivery::Insert;
    session.focus = Some(snapshot);
    session.updated_ms = now_ms;
    Outcome {
        state: CoreState {
            session: Some(session),
            results: state.results.clone(),
        },
        effects: Vec::new(),
        output: CommandOutput::Empty,
    }
}

fn recheck_focus(state: &CoreState, current: FocusSnapshot, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    let Some(origin) = session.focus else {
        let mut session = session.clone();
        session.copy_only = true;
        session.updated_ms = now_ms;
        return Outcome {
            state: CoreState {
                session: Some(session),
                results: state.results.clone(),
            },
            effects: Vec::new(),
            output: CommandOutput::CopyOnly,
        };
    };
    match delivery_after_recheck(origin, current) {
        Delivery::Insert => {
            let mut session = session.clone();
            session.copy_only = false;
            session.updated_ms = now_ms;
            Outcome {
                state: CoreState {
                    session: Some(session),
                    results: state.results.clone(),
                },
                effects: Vec::new(),
                output: CommandOutput::Empty,
            }
        }
        Delivery::CopyOnly => {
            let mut session = session.clone();
            session.copy_only = true;
            session.updated_ms = now_ms;
            Outcome {
                state: CoreState {
                    session: Some(session),
                    results: state.results.clone(),
                },
                effects: Vec::new(),
                output: CommandOutput::CopyOnly,
            }
        }
        Delivery::Discard => {
            let cleared = cancel(state);
            Outcome {
                state: cleared.state,
                effects: cleared.effects,
                output: CommandOutput::Discarded,
            }
        }
    }
}

fn explicit_copy(state: &CoreState) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if session.phase != Phase::Reviewing {
        return unchanged(state);
    }
    let Some(text) = session.accepted_final.clone() else {
        return unchanged(state);
    };
    if text.is_empty() {
        return unchanged(state);
    }
    Outcome {
        state: state.clone(),
        effects: vec![Effect::CopyText { text }],
        output: CommandOutput::Empty,
    }
}

fn lock_session(state: &CoreState) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    Outcome {
        state: CoreState::new(),
        effects: vec![Effect::Dispose {
            session_id: session.id,
        }],
        output: CommandOutput::Empty,
    }
}

/// Restarts the idle time. The revision stays, because no content changed.
fn keep_review(state: &CoreState, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if session.phase != Phase::Reviewing {
        return unchanged(state);
    }
    let mut session = session.clone();
    session.updated_ms = now_ms;
    session.review_warning = false;
    Outcome {
        state: CoreState {
            session: Some(session),
            results: state.results.clone(),
        },
        effects: Vec::new(),
        output: CommandOutput::Empty,
    }
}

fn expire_review(state: &CoreState, now_ms: u64) -> Outcome {
    let Some(session) = &state.session else {
        return unchanged(state);
    };
    if session.phase != Phase::Reviewing {
        return unchanged(state);
    }
    let idle = now_ms.saturating_sub(session.updated_ms);
    if idle >= REVIEW_EXPIRE_MS {
        return lock_session(state);
    }
    if idle >= REVIEW_WARN_MS && !session.review_warning {
        let mut session = session.clone();
        session.review_warning = true;
        return Outcome {
            state: CoreState {
                session: Some(session),
                results: state.results.clone(),
            },
            effects: Vec::new(),
            output: CommandOutput::Empty,
        };
    }
    unchanged(state)
}

fn command_result(state: &CoreState, command: &DomainCommand) -> Outcome {
    if let Some(cached) = state.results.get(&command.request_id) {
        return Outcome {
            state: state.clone(),
            effects: Vec::new(),
            output: cached.clone(),
        };
    }
    if command.request_id.is_empty() || command.version != PROTOCOL_VERSION {
        return remember(
            state,
            &command.request_id,
            CommandOutput::Rejected(RejectCode::InvalidPayload),
        );
    }

    // Native identity wins. `claimed_role` is the renderer label and may be forged.
    let _claimed_role = command.claimed_role;
    if command.native_caller != command.kind.allowed_role() {
        return remember(state, &command.request_id, CommandOutput::Denied);
    }

    let Some(session) = &state.session else {
        return remember(
            state,
            &command.request_id,
            CommandOutput::Review {
                original: String::new(),
            },
        );
    };
    if command.session_id.is_some_and(|id| id != session.id) {
        return remember(
            state,
            &command.request_id,
            CommandOutput::Rejected(RejectCode::StaleSession),
        );
    }
    if command
        .expected_revision
        .is_some_and(|revision| revision != session.revision)
    {
        return remember(
            state,
            &command.request_id,
            CommandOutput::Rejected(RejectCode::RevisionConflict),
        );
    }

    let original = session.accepted_final.clone().unwrap_or_default();
    remember(
        state,
        &command.request_id,
        CommandOutput::Review { original },
    )
}

/// Review text is never kept here. Reading it again has no effect to deduplicate.
fn remember(state: &CoreState, request_id: &str, output: CommandOutput) -> Outcome {
    if request_id.is_empty() || matches!(output, CommandOutput::Review { .. }) {
        return Outcome {
            state: state.clone(),
            effects: Vec::new(),
            output,
        };
    }
    let mut results = state.results.clone();
    results.insert(request_id.to_string(), output.clone());
    Outcome {
        state: CoreState {
            session: state.session.clone(),
            results,
        },
        effects: Vec::new(),
        output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENTINEL: &str = "SENTINEL_REVIEW_TEXT";

    fn replay_until_cancel() -> (CoreState, Vec<Effect>) {
        let mut state = CoreState::new();
        let mut effects = Vec::new();
        let steps = [
            (
                DomainEvent::KeyDown {
                    new_session_id: SessionId::new(7),
                },
                5_000,
            ),
            (
                DomainEvent::KeyDown {
                    new_session_id: SessionId::new(8),
                },
                5_010,
            ),
            (DomainEvent::Release, 5_250),
            (DomainEvent::Cancel, 5_260),
        ];
        for (event, now_ms) in steps {
            let outcome = reduce(&state, &event, now_ms);
            effects.extend(outcome.effects);
            state = outcome.state;
        }
        (state, effects)
    }

    #[test]
    fn t01_replay_duplicate_key_down_release_cancel_and_late_final() {
        let (state, effects) = replay_until_cancel();
        assert!(state.session().is_none());
        assert_eq!(
            effects
                .iter()
                .filter(|effect| matches!(effect, Effect::OpenCapture { .. }))
                .count(),
            1,
            "duplicate key-down must not open a second capture"
        );
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, Effect::CommitWrite { .. })),
            "cancel before commit must not write"
        );

        let late = reduce(
            &state,
            &DomainEvent::Final(FinalTranscript {
                session_id: SessionId::new(7),
                generation: Generation::new(2),
                text: SENTINEL.to_string(),
            }),
            5_260,
        );
        assert!(late.state.session().is_none());
        assert!(late.effects.is_empty());
        assert!(late.output.disclosed_text().is_none());
        assert!(!format!("{late:?}").contains(SENTINEL));
    }

    #[test]
    fn cancel_while_recording_closes_the_open_capture() {
        let started = reduce(
            &CoreState::new(),
            &DomainEvent::KeyDown {
                new_session_id: SessionId::new(4),
            },
            5_000,
        );
        let cancelled = reduce(&started.state, &DomainEvent::Cancel, 5_100);
        assert!(cancelled.state.session().is_none());
        assert!(cancelled.effects.iter().any(|effect| matches!(
            effect,
            Effect::CloseCapture {
                generation,
                ..
            } if generation.get() == 1
        )));
        assert!(!cancelled
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::CommitWrite { .. })));
    }

    #[test]
    fn release_uses_the_injected_clock_and_bumps_generation() {
        let started = reduce(
            &CoreState::new(),
            &DomainEvent::KeyDown {
                new_session_id: SessionId::new(1),
            },
            5_000,
        );
        let released = reduce(&started.state, &DomainEvent::Release, 5_250);
        let session = released.state.session().expect("decoding session");
        assert_eq!(session.phase(), Phase::Decoding);
        assert_eq!(session.generation().get(), 2);
        assert_eq!(session.updated_ms(), 5_250);
        assert_eq!(session.id(), SessionId::new(1));
    }

    #[test]
    fn silence_disposes_without_a_write() {
        let mut state = reduce(
            &CoreState::new(),
            &DomainEvent::KeyDown {
                new_session_id: SessionId::new(1),
            },
            1,
        )
        .state;
        state = reduce(&state, &DomainEvent::Release, 2).state;
        let outcome = reduce(
            &state,
            &DomainEvent::Final(FinalTranscript {
                session_id: SessionId::new(1),
                generation: Generation::new(2),
                text: "   ".to_string(),
            }),
            3,
        );
        assert!(outcome.state.session().is_none());
        assert!(!outcome
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::CommitWrite { .. })));
    }

    #[test]
    fn write_claim_is_stored_before_the_single_commit_effect() {
        let state = reviewing_state();
        let first = reduce(&state, &DomainEvent::ConfirmWrite, 9);
        let claim = first
            .state
            .session()
            .expect("committing")
            .write_claim()
            .expect("claim stored before the port runs")
            .clone();
        assert_eq!(first.state.session().unwrap().phase(), Phase::Committing);
        assert_eq!(first.effects, vec![Effect::CommitWrite { claim }]);

        let second = reduce(&first.state, &DomainEvent::ConfirmWrite, 10);
        assert!(second.effects.is_empty());
    }

    #[test]
    fn unknown_write_blocks_a_second_claim() {
        let state = reviewing_state();
        let committing = reduce(&state, &DomainEvent::ConfirmWrite, 9).state;
        let settled = reduce(
            &committing,
            &DomainEvent::WriteSettled {
                outcome: InsertOutcome::Unknown,
            },
            11,
        );
        assert_eq!(settled.state.session().unwrap().phase(), Phase::Reviewing);
        assert!(settled.state.session().unwrap().write_blocked());
        assert!(settled.effects.is_empty());
        let retry = reduce(&settled.state, &DomainEvent::ConfirmWrite, 12);
        assert!(retry.effects.is_empty());
    }

    #[test]
    fn cancel_during_commit_does_not_drop_the_claim() {
        let state = reviewing_state();
        let committing = reduce(&state, &DomainEvent::ConfirmWrite, 9).state;
        let cancelled = reduce(&committing, &DomainEvent::Cancel, 10);
        assert_eq!(cancelled.state, committing);
        assert!(cancelled.effects.is_empty());
    }

    #[test]
    fn forged_overlay_label_returns_no_review_text() {
        let state = reviewing_state();
        let denied = reduce(
            &state,
            &DomainEvent::Command(review_command(
                WindowRole::Overlay,
                WindowRole::Review,
                "r1",
            )),
            4,
        );
        assert_eq!(denied.output, CommandOutput::Denied);
        assert!(denied.output.disclosed_text().is_none());
        assert!(denied.effects.is_empty());
        assert!(!format!("{:?}", denied.output).contains(SENTINEL));

        let allowed = reduce(
            &state,
            &DomainEvent::Command(review_command(
                WindowRole::Review,
                WindowRole::Overlay,
                "r2",
            )),
            4,
        );
        assert_eq!(allowed.output.disclosed_text(), Some(SENTINEL));
        assert!(allowed.effects.is_empty());
    }

    #[test]
    fn duplicate_request_id_does_not_repeat_work() {
        let state = reviewing_state();
        let command = review_command(WindowRole::Overlay, WindowRole::Review, "same");
        let first = reduce(&state, &DomainEvent::Command(command.clone()), 4);
        let second = reduce(&first.state, &DomainEvent::Command(command), 5);
        assert_eq!(second.output, CommandOutput::Denied);
        assert_eq!(
            second.state.session().unwrap().revision(),
            state.session().unwrap().revision()
        );
    }

    #[test]
    fn disclosed_text_leaves_with_the_session() {
        let state = reviewing_state();
        let command = review_command(WindowRole::Review, WindowRole::Review, "read");
        let read = reduce(&state, &DomainEvent::Command(command.clone()), 4);
        assert_eq!(read.output.disclosed_text(), Some(SENTINEL));
        for event in [DomainEvent::Cancel, DomainEvent::Lock] {
            let closed = reduce(&read.state, &event, 5).state;
            assert!(!format!("{closed:?}").contains(SENTINEL));
            let again = reduce(&closed, &DomainEvent::Command(command.clone()), 6);
            assert!(!format!("{again:?}").contains(SENTINEL));
        }
    }

    #[test]
    fn stale_final_generation_is_ignored() {
        let state = reduce(
            &CoreState::new(),
            &DomainEvent::KeyDown {
                new_session_id: SessionId::new(3),
            },
            1,
        )
        .state;
        let state = reduce(&state, &DomainEvent::Release, 2).state;
        let stale = reduce(
            &state,
            &DomainEvent::Final(FinalTranscript {
                session_id: SessionId::new(3),
                generation: Generation::new(1),
                text: SENTINEL.to_string(),
            }),
            3,
        );
        assert_eq!(stale.state.session().unwrap().phase(), Phase::Decoding);
        assert!(stale.state.session().unwrap().accepted_final().is_none());
        assert!(!format!("{stale:?}").contains(SENTINEL));
    }

    fn reviewing_state() -> CoreState {
        let state = reduce(
            &CoreState::new(),
            &DomainEvent::KeyDown {
                new_session_id: SessionId::new(7),
            },
            1,
        )
        .state;
        let state = reduce(&state, &DomainEvent::Release, 2).state;
        reduce(
            &state,
            &DomainEvent::Final(FinalTranscript {
                session_id: SessionId::new(7),
                generation: Generation::new(2),
                text: format!("  {SENTINEL}  "),
            }),
            3,
        )
        .state
    }

    fn review_command(native: WindowRole, claimed: WindowRole, request_id: &str) -> DomainCommand {
        DomainCommand {
            version: PROTOCOL_VERSION,
            request_id: request_id.to_string(),
            session_id: Some(SessionId::new(7)),
            expected_revision: Some(Revision::new(3)),
            native_caller: native,
            claimed_role: claimed,
            kind: CommandKind::ReadReview,
        }
    }
}
