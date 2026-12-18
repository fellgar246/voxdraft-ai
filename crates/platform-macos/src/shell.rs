use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cloud_policy::{billing_month, Ledger, BUDGET_MICRO_USD, PAUSE_MICRO_USD};
use writing_engine::{
    apply_dictionary, held_out_plan, preview_mode, review_candidate, Dictionary, DictionaryError,
    Flag, Mode, ModeSwitches,
};

#[cfg(test)]
use voice_core::{Access, TargetKind};
use voice_core::{
    CaptureEvent, Clock, CommandKind, CommandOutput, Coordinator, DomainCommand, FakeClock,
    FocusSnapshot, ManualRecogniser, MemoryCapture, MemoryInserter, Recogniser, StartBlock,
    StartGate, StartIntent, SystemClock, WindowRole, PROTOCOL_VERSION,
};

use crate::probes::{FailClosedProbes, Probes};
use crate::shortcut::{configure_shortcut, ShortcutBook, ShortcutError};

pub struct LocalPreview {
    pub mode: Mode,
    pub original: String,
    pub candidate: Option<String>,
    pub flags: Vec<Flag>,
    pub enabled: bool,
    pub wider_use: bool,
    pub writes: u32,
}

pub struct BudgetSnapshot {
    pub month: String,
    pub settled_micro: i64,
    pub pending_micro: i64,
    pub remaining_micro: i64,
    pub pause_usd: i64,
    pub budget_usd: i64,
    pub warning_usd: Option<u8>,
}

struct LocalStore {
    dictionary_path: Option<PathBuf>,
    dictionary: Result<Dictionary, DictionaryError>,
    ledger: Option<Ledger>,
}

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
    store: LocalStore,
    writing_mode: Mode,
    switches: ModeSwitches,
    model_ready: bool,
}

pub struct IdleRecogniser;

impl Recogniser for IdleRecogniser {
    fn transcribe(&mut self, _ctx: &voice_core::TranscribeContext) -> Option<String> {
        None
    }
}

impl DesktopShell<SystemClock> {
    /// `data_dir` is chosen by the host. A missing directory leaves stores closed.
    pub fn production(data_dir: Option<&Path>) -> Self {
        Self::assemble(
            SystemClock,
            FailClosedProbes::snapshot(),
            Box::new(IdleRecogniser),
            MemoryCapture::new(),
            data_dir,
        )
    }
}

impl DesktopShell<FakeClock> {
    pub fn test(probes: Probes) -> (Self, ManualRecogniser) {
        let dir = fresh_store_dir();
        Self::test_at(probes, &dir)
    }

    pub fn test_at(probes: Probes, data_dir: &Path) -> (Self, ManualRecogniser) {
        let capture = MemoryCapture::new();
        let recogniser = ManualRecogniser::new();
        let shell = Self::assemble(
            FakeClock::new(1_000),
            probes,
            Box::new(recogniser.clone()),
            capture,
            Some(data_dir),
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
        data_dir: Option<&Path>,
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
            store: open_store(data_dir),
            writing_mode: Mode::Raw,
            switches: ModeSwitches::default(),
            model_ready: false,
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

    pub fn writing_mode(&self) -> Mode {
        self.writing_mode
    }

    pub fn wider_use(&self) -> bool {
        held_out_plan(self.writing_mode).wider_use_enabled
    }

    pub fn professional_switch(&self) -> bool {
        self.switches.professional
    }

    pub fn translate_switch(&self) -> bool {
        self.switches.translate
    }

    pub fn developer_switch(&self) -> bool {
        self.switches.developer
    }

    pub fn model_ready(&self) -> bool {
        self.model_ready
    }

    pub fn set_writing_mode(&mut self, mode: Mode) {
        self.writing_mode = mode;
    }

    /// Extended modes only. Raw and Clean are selected, not switched.
    pub fn set_writing_switch(&mut self, mode: Mode, enabled: bool) -> bool {
        match mode {
            Mode::Professional => self.switches.professional = enabled,
            Mode::Translate => self.switches.translate = enabled,
            Mode::Developer => self.switches.developer = enabled,
            Mode::Raw | Mode::Clean => return false,
        }
        true
    }

    pub fn dictionary_entries(&self) -> Result<&[(String, String)], DictionaryError> {
        self.store
            .dictionary
            .as_ref()
            .map(Dictionary::entries)
            .map_err(|error| *error)
    }

    pub fn add_dictionary(
        &mut self,
        phrase: &str,
        replacement: &str,
    ) -> Result<(), DictionaryError> {
        self.mutate_dictionary(|dictionary| dictionary.add(phrase, replacement))
    }

    pub fn edit_dictionary(
        &mut self,
        phrase: &str,
        replacement: &str,
    ) -> Result<(), DictionaryError> {
        self.mutate_dictionary(|dictionary| dictionary.edit(phrase, replacement))
    }

    pub fn remove_dictionary(&mut self, phrase: &str) -> Result<(), DictionaryError> {
        self.mutate_dictionary(|dictionary| dictionary.remove(phrase))
    }

    pub fn preview_terms(&self, original: &str) -> Result<(String, String), DictionaryError> {
        let dictionary = self.store.dictionary.as_ref().map_err(|error| *error)?;
        let raw = preview_mode(Mode::Raw, original, dictionary, ModeSwitches::default());
        Ok((
            raw.candidate.unwrap_or_else(|| original.to_string()),
            apply_dictionary(original, dictionary),
        ))
    }

    pub fn preview_writing(
        &self,
        mode: Mode,
        original: &str,
    ) -> Result<LocalPreview, DictionaryError> {
        let stored = match &self.store.dictionary {
            Ok(dictionary) => dictionary.clone(),
            Err(error) if mode == Mode::Developer => return Err(*error),
            Err(_) => Dictionary::default(),
        };
        let preview = preview_mode(mode, original, &stored, self.switches);
        let flags = preview
            .candidate
            .as_deref()
            .map(|candidate| review_candidate(original, candidate))
            .unwrap_or_default();
        Ok(LocalPreview {
            mode: preview.mode,
            original: preview.original,
            candidate: preview.candidate,
            flags,
            enabled: preview.enabled,
            wider_use: preview.wider_use,
            writes: preview.writes,
        })
    }

    pub fn budget(&mut self) -> Option<BudgetSnapshot> {
        let ledger = self.store.ledger.as_ref()?;
        let month = billing_month(self.coordinator.clock_mut().now_ms());
        let account = ledger.account(&month).ok()?;
        let committed = account.settled_micro.saturating_add(account.pending_micro);
        Some(BudgetSnapshot {
            month,
            settled_micro: account.settled_micro,
            pending_micro: account.pending_micro,
            remaining_micro: PAUSE_MICRO_USD.saturating_sub(committed),
            pause_usd: PAUSE_MICRO_USD / 1_000_000,
            budget_usd: BUDGET_MICRO_USD / 1_000_000,
            warning_usd: Ledger::warning_usd(committed),
        })
    }

    fn mutate_dictionary(
        &mut self,
        change: impl FnOnce(&mut Dictionary) -> Result<(), DictionaryError>,
    ) -> Result<(), DictionaryError> {
        let path = self
            .store
            .dictionary_path
            .clone()
            .ok_or(DictionaryError::Unavailable)?;
        let current = self.store.dictionary.as_ref().map_err(|error| *error)?;
        let mut next = current.clone();
        change(&mut next)?;
        next.save(&path)?;
        self.store.dictionary = Ok(next);
        Ok(())
    }
}

fn open_store(data_dir: Option<&Path>) -> LocalStore {
    let Some(dir) = data_dir else {
        return LocalStore::closed();
    };
    if std::fs::create_dir_all(dir).is_err() {
        return LocalStore::closed();
    }
    let dictionary_path = dir.join("dictionary.tsv");
    let dictionary = Dictionary::open(&dictionary_path);
    let ledger = Ledger::open(&dir.join("ledger.sqlite")).ok();
    LocalStore {
        dictionary_path: dictionary.is_ok().then_some(dictionary_path),
        dictionary,
        ledger,
    }
}

fn fresh_store_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("voxdraft-store-{}-{id}", std::process::id()))
}

impl LocalStore {
    fn closed() -> Self {
        Self {
            dictionary_path: None,
            dictionary: Err(DictionaryError::Unavailable),
            ledger: None,
        }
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
