use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::clock::Clock;
use crate::delivery::FocusSnapshot;
use crate::gate::{StartGate, StartIntent};
use crate::model::{Generation, Session, SessionId};
use crate::ports::{CancelToken, CaptureDevice, Inserter, Recogniser, TranscribeContext};
use crate::reducer::{
    reduce, CommandOutput, CoreState, DomainCommand, DomainEvent, Effect, FinalTranscript,
};

enum Job {
    Decode {
        session_id: SessionId,
        generation: Generation,
        language: String,
    },
    Shutdown,
}

/// Serialises session events and runs recognition on one worker thread.
pub struct Coordinator<C: Clock> {
    clock: C,
    state: CoreState,
    next_session: u64,
    capture: Box<dyn CaptureDevice>,
    inserter: Box<dyn Inserter>,
    language: String,
    jobs: Option<Sender<Job>>,
    completions: Receiver<FinalTranscript>,
    worker: Option<JoinHandle<()>>,
    cancel: CancelToken,
    copied: Option<String>,
    audit: Vec<String>,
}

impl<C: Clock> Coordinator<C> {
    pub fn start(
        clock: C,
        capture: Box<dyn CaptureDevice>,
        inserter: Box<dyn Inserter>,
        recogniser: Box<dyn Recogniser>,
    ) -> Self {
        let (job_tx, job_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let cancel = CancelToken::new();
        let worker_cancel = cancel.clone();
        let worker = thread::Builder::new()
            .name("voxdraft-worker".to_string())
            .spawn(move || worker_loop(job_rx, done_tx, recogniser, worker_cancel))
            .expect("spawn worker");
        Self {
            clock,
            state: CoreState::new(),
            next_session: 0,
            capture,
            inserter,
            language: "es".to_string(),
            jobs: Some(job_tx),
            completions: done_rx,
            worker: Some(worker),
            cancel,
            copied: None,
            audit: Vec::new(),
        }
    }

    pub fn clock_mut(&mut self) -> &mut C {
        &mut self.clock
    }

    pub fn state(&self) -> &CoreState {
        &self.state
    }

    pub fn session(&self) -> Option<&Session> {
        self.state.session()
    }

    pub fn key_down(&mut self) -> CommandOutput {
        self.next_session = self.next_session.saturating_add(1);
        let new_session_id = SessionId::new(self.next_session);
        self.dispatch(DomainEvent::KeyDown { new_session_id })
    }

    /// Starts capture only when the supplied permission and target gate allows it.
    pub fn request_start(&mut self, intent: StartIntent, gate: StartGate) -> CommandOutput {
        self.next_session = self.next_session.saturating_add(1);
        let new_session_id = SessionId::new(self.next_session);
        self.dispatch(DomainEvent::RequestStart {
            new_session_id,
            intent,
            gate,
        })
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn set_language(&mut self, language: &str) {
        self.language = language.to_string();
    }

    pub fn release(&mut self) -> CommandOutput {
        self.dispatch(DomainEvent::Release)
    }

    pub fn cancel(&mut self) -> CommandOutput {
        self.dispatch(DomainEvent::Cancel)
    }

    pub fn submit(&mut self, command: DomainCommand) -> CommandOutput {
        self.dispatch(DomainEvent::Command(command))
    }

    pub fn confirm_write(&mut self) -> CommandOutput {
        self.dispatch(DomainEvent::ConfirmWrite)
    }

    pub fn bind_focus(&mut self, snapshot: FocusSnapshot) -> CommandOutput {
        let output = self.dispatch(DomainEvent::BindFocus(snapshot));
        self.audit.push("focus_bound".to_string());
        output
    }

    pub fn recheck_focus(&mut self, snapshot: FocusSnapshot) -> CommandOutput {
        let output = self.dispatch(DomainEvent::RecheckFocus(snapshot));
        self.audit.push("focus_rechecked".to_string());
        output
    }

    pub fn copy_text(&mut self) -> Option<String> {
        self.dispatch(DomainEvent::ExplicitCopy);
        self.copied.take()
    }

    pub fn lock(&mut self) -> CommandOutput {
        let output = self.dispatch(DomainEvent::Lock);
        self.audit.push("locked".to_string());
        output
    }

    pub fn keep_review(&mut self) -> CommandOutput {
        self.dispatch(DomainEvent::KeepReview)
    }

    pub fn expire_review(&mut self) -> CommandOutput {
        let had_session = self.state.session().is_some();
        let warned = self.review_warning();
        let output = self.dispatch(DomainEvent::ExpireReview);
        if had_session && self.state.session().is_none() {
            self.audit.push("expired".to_string());
        } else if !warned && self.review_warning() {
            self.audit.push("review_warning".to_string());
        }
        output
    }

    fn review_warning(&self) -> bool {
        self.state
            .session()
            .is_some_and(|session| session.review_warning())
    }

    pub fn audit(&self) -> &[String] {
        &self.audit
    }

    /// Applies one worker completion. Returns false on timeout or disconnect.
    pub fn recv_completion(&mut self, timeout: Duration) -> bool {
        match self.completions.recv_timeout(timeout) {
            Ok(transcript) => {
                self.dispatch(DomainEvent::Final(transcript));
                true
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => false,
        }
    }

    /// Applies one already finished decode. Returns false when none is waiting.
    pub fn try_completion(&mut self) -> bool {
        match self.completions.try_recv() {
            Ok(transcript) => {
                self.dispatch(DomainEvent::Final(transcript));
                true
            }
            Err(_) => false,
        }
    }

    fn dispatch(&mut self, event: DomainEvent) -> CommandOutput {
        let now_ms = self.clock.now_ms();
        let outcome = reduce(&self.state, &event, now_ms);
        self.state = outcome.state;
        let output = outcome.output;
        self.apply_effects(outcome.effects, now_ms);
        output
    }

    fn apply_effects(&mut self, effects: Vec<Effect>, now_ms: u64) {
        for effect in effects {
            match effect {
                Effect::OpenCapture {
                    session_id,
                    generation,
                } => self.capture.open(session_id, generation, now_ms),
                Effect::CloseCapture {
                    session_id,
                    generation,
                } => self.capture.close(session_id, generation, now_ms),
                Effect::StartDecode {
                    session_id,
                    generation,
                } => {
                    if let Some(jobs) = &self.jobs {
                        let _ = jobs.send(Job::Decode {
                            session_id,
                            generation,
                            language: self.language.clone(),
                        });
                    }
                }
                Effect::Invalidate {
                    session_id,
                    generation,
                } => self.capture.invalidate(session_id, generation, now_ms),
                Effect::Dispose { session_id } => self.capture.dispose(session_id, now_ms),
                Effect::CopyText { text } => {
                    self.audit.push("explicit_copy".to_string());
                    self.copied = Some(text);
                }
                Effect::CommitWrite { claim } => {
                    // The reducer stored `claim` on the session before this call.
                    let outcome = self.inserter.commit(&claim, now_ms);
                    let settled =
                        reduce(&self.state, &DomainEvent::WriteSettled { outcome }, now_ms);
                    self.state = settled.state;
                    self.apply_effects(settled.effects, now_ms);
                }
            }
        }
    }
}

impl<C: Clock> Drop for Coordinator<C> {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(jobs) = self.jobs.take() {
            let _ = jobs.send(Job::Shutdown);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn worker_loop(
    jobs: Receiver<Job>,
    done: Sender<FinalTranscript>,
    mut recogniser: Box<dyn Recogniser>,
    cancel: CancelToken,
) {
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Shutdown => break,
            Job::Decode {
                session_id,
                generation,
                language,
            } => {
                let ctx = TranscribeContext {
                    session_id,
                    generation,
                    cancel: cancel.clone(),
                    language,
                };
                if let Some(text) = recogniser.transcribe(&ctx) {
                    if done
                        .send(FinalTranscript {
                            session_id,
                            generation,
                            text,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    }
}
