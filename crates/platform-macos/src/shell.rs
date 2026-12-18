use std::collections::BTreeMap;

#[cfg(test)]
use voice_core::{Access, TargetKind};
use voice_core::{
    CaptureEvent, Clock, CommandKind, CommandOutput, Coordinator, DomainCommand, FakeClock,
    FocusSnapshot, ManualRecogniser, MemoryCapture, MemoryInserter, Recogniser, StartBlock,
    StartGate, StartIntent, SystemClock, WindowRole, PROTOCOL_VERSION,
};

use crate::probes::{FailClosedProbes, Probes};
use crate::shortcut::{configure_shortcut, ShortcutBook, ShortcutError};

/// Desktop coordinator with fail-closed probes and a shortcut book.
pub struct DesktopShell<C: Clock> {
    coordinator: Coordinator<C>,
    capture: MemoryCapture,
    probes: Probes,
    shortcuts: ShortcutBook,
    language: String,
    focus_window: u64,
    focus_field: u64,
    clipboard: String,
    responses: BTreeMap<String, String>,
}

pub struct IdleRecogniser;

impl Recogniser for IdleRecogniser {
    fn transcribe(&mut self, _ctx: &voice_core::TranscribeContext) -> Option<String> {
        None
    }
}

impl DesktopShell<SystemClock> {
    pub fn production() -> Self {
        Self::assemble(
            SystemClock,
            FailClosedProbes::snapshot(),
            Box::new(IdleRecogniser),
            MemoryCapture::new(),
        )
    }
}

impl DesktopShell<FakeClock> {
    pub fn test(probes: Probes) -> (Self, ManualRecogniser) {
        let capture = MemoryCapture::new();
        let recogniser = ManualRecogniser::new();
        let shell = Self::assemble(
            FakeClock::new(1_000),
            probes,
            Box::new(recogniser.clone()),
            capture,
        );
        (shell, recogniser)
    }
}

impl<C: Clock> DesktopShell<C> {
    fn assemble(
        clock: C,
        probes: Probes,
        recogniser: Box<dyn Recogniser>,
        capture: MemoryCapture,
    ) -> Self {
        let coordinator = Coordinator::start(
            clock,
            Box::new(capture.clone()),
            Box::new(MemoryInserter::default()),
            recogniser,
        );
        Self {
            coordinator,
            capture,
            probes,
            shortcuts: ShortcutBook::default(),
            language: "es".to_string(),
            focus_window: 1,
            focus_field: 1,
            clipboard: "CLIPBOARD_KEEP".to_string(),
            responses: BTreeMap::new(),
        }
    }

    pub fn set_probes(&mut self, probes: Probes) {
        self.probes = probes;
    }

    pub fn opens(&self) -> usize {
        self.capture
            .events()
            .iter()
            .filter(|event| matches!(event, CaptureEvent::Open { .. }))
            .count()
    }

    pub fn shortcut(&self) -> &str {
        self.shortcuts.binding()
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn coordinator_session(&self) -> Option<&voice_core::Session> {
        self.coordinator.session()
    }

    pub fn hold_shortcut(&mut self) -> CommandOutput {
        let output = self
            .coordinator
            .request_start(StartIntent::Shortcut, self.gate());
        self.note_start(output)
    }

    pub fn confirm_preview(&mut self) -> CommandOutput {
        let output = self
            .coordinator
            .request_start(StartIntent::DeliberatePreview, self.gate());
        self.note_start(output)
    }

    pub fn move_focus_within_window(&mut self, field: u64) {
        self.focus_field = field;
    }

    pub fn accept_insertion(&mut self) -> &'static str {
        match self.coordinator.recheck_focus(self.snapshot()) {
            CommandOutput::Discarded => "discarded",
            CommandOutput::CopyOnly => "TARGET_CHANGED",
            _ => {
                self.coordinator.confirm_write();
                match self.coordinator.session() {
                    None => "written",
                    Some(session) if session.write_blocked() => "WRITE_UNKNOWN",
                    Some(_) => "pending",
                }
            }
        }
    }

    pub fn copy_explicit(&mut self) -> bool {
        match self.coordinator.copy_text() {
            Some(text) => {
                self.clipboard = text;
                true
            }
            None => false,
        }
    }

    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }

    pub fn persisted(&self) -> String {
        format!(
            "language={} shortcut={}",
            self.language,
            self.shortcuts.binding()
        )
    }

    pub fn lock_session(&mut self) {
        self.coordinator.lock();
    }

    pub fn expire_review(&mut self) {
        self.coordinator.expire_review();
    }

    fn note_start(&mut self, output: CommandOutput) -> CommandOutput {
        if matches!(output, CommandOutput::Empty) {
            let snapshot = self.snapshot();
            self.coordinator.bind_focus(snapshot);
        }
        output
    }

    fn snapshot(&self) -> FocusSnapshot {
        FocusSnapshot {
            window: self.focus_window,
            field: self.focus_field,
            target: self.probes.target,
        }
    }

    pub fn configure(&mut self, language: &str, shortcut: &str) -> Result<(), ShellConfigError> {
        if language != "en" && language != "es" {
            return Err(ShellConfigError::Language);
        }
        configure_shortcut(&mut self.shortcuts, shortcut).map_err(ShellConfigError::Shortcut)?;
        self.language = language.to_string();
        self.coordinator.set_language(language);
        Ok(())
    }

    pub fn read_review(
        &mut self,
        native: WindowRole,
        claimed: WindowRole,
        request_id: &str,
    ) -> CommandOutput {
        let (session_id, revision) = match self.coordinator.session() {
            Some(session) => (Some(session.id()), Some(session.revision())),
            None => (None, None),
        };
        self.coordinator.submit(DomainCommand {
            version: PROTOCOL_VERSION,
            request_id: request_id.to_string(),
            session_id,
            expected_revision: revision,
            native_caller: native,
            claimed_role: claimed,
            kind: CommandKind::ReadReview,
        })
    }

    fn gate(&self) -> StartGate {
        StartGate {
            microphone: self.probes.microphone,
            accessibility: self.probes.accessibility,
            target: self.probes.target,
        }
    }

    pub(crate) fn remember(&mut self, request_id: &str, body: String) -> String {
        if request_id.is_empty() {
            return body;
        }
        if let Some(previous) = self.responses.get(request_id) {
            return previous.clone();
        }
        self.responses.insert(request_id.to_string(), body.clone());
        body
    }

    pub(crate) fn cached(&self, request_id: &str) -> Option<String> {
        self.responses.get(request_id).cloned()
    }

    pub(crate) fn probes(&self) -> Probes {
        self.probes
    }

    pub(crate) fn coordinator_mut(&mut self) -> &mut Coordinator<C> {
        &mut self.coordinator
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellConfigError {
    Language,
    Shortcut(ShortcutError),
}

pub fn block_code(reason: StartBlock) -> &'static str {
    match reason {
        StartBlock::MicrophoneDenied => "MICROPHONE_DENIED",
        StartBlock::SecureField => "SECURE_FIELD",
        StartBlock::ExcludedApp => "EXCLUDED_APP",
        StartBlock::NeedsDeliberatePreview => "PREVIEW_REQUIRED",
        StartBlock::AccessibilityDenied => "ACCESSIBILITY_DENIED",
    }
}

#[cfg(test)]
pub fn granted(target: TargetKind) -> Probes {
    Probes {
        microphone: Access::Granted,
        accessibility: Access::Granted,
        target,
    }
}
