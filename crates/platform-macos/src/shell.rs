use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use cloud_policy::{
    billing_month, discover_profile_name, load_foundation, FoundationStatus, Ledger,
    BUDGET_MICRO_USD, PAUSE_MICRO_USD,
};
use speech_engine::ModelId;
use writing_engine::{
    apply_dictionary, clean_locally, held_out_plan, preview_mode, review_candidate, Dictionary,
    DictionaryError, Flag, Mode, ModeSwitches,
};

#[cfg(test)]
use voice_core::{Access, TargetKind};
use voice_core::{
    CaptureDevice, CaptureEvent, Clock, CommandKind, CommandOutput, Coordinator, DomainCommand,
    FakeClock, FocusSnapshot, Inserter, ManualRecogniser, MemoryCapture, MemoryInserter,
    Recogniser, StartBlock, StartGate, StartIntent, SystemClock, WindowRole, PROTOCOL_VERSION,
};

use crate::device::{DeviceCapture, InsertJob, NativeInserter};
use crate::model::{host_code, ModelHost, SampleSlot, SpeechRecogniser};
use crate::native::{self, FocusIds, PrivacyPage};
use crate::probes::{live_snapshot, prompt_from_access, Probes, PromptState};
use crate::settings::{is_language, Settings};
use crate::shortcut::{configure_shortcut, ShortcutError};

pub struct LocalPreview {
    pub mode: Mode,
    pub original: String,
    pub candidate: Option<String>,
    pub flags: Vec<Flag>,
    pub enabled: bool,
    pub wider_use: bool,
    pub writes: u32,
}

/// Local cleanup of the reviewed text. It is derived on request and never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub text: String,
    pub flags: Vec<Flag>,
}

/// Which reviewed text an action uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Variant {
    Original,
    Candidate,
    /// Text the person changed in Review. It is used once and not kept with the session.
    Edited(String),
}

pub struct BudgetSnapshot {
    pub month: String,
    pub settled_micro: i64,
    pub pending_micro: i64,
    pub remaining_micro: i64,
    pub pause_usd: i64,
    pub budget_usd: i64,
    pub warning_usd: Option<u8>,
    pub foundation: FoundationStatus,
}

struct LocalStore {
    dictionary_path: Option<PathBuf>,
    dictionary: Result<Dictionary, DictionaryError>,
    ledger: Option<Ledger>,
    foundation_path: Option<PathBuf>,
    settings_path: Option<PathBuf>,
}

enum CapturePort {
    Memory(MemoryCapture),
    Device(DeviceCapture),
}

/// Desktop coordinator with permission probes and a shortcut book.
pub struct DesktopShell<C: Clock> {
    coordinator: Coordinator<C>,
    capture: CapturePort,
    probes: Probes,
    microphone_prompt: PromptState,
    accessibility_prompt: PromptState,
    /// Whether the shortcut listener was last started with Accessibility granted.
    shortcut_trusted: bool,
    shortcut_active: bool,
    /// Why the last press of the shortcut did not start a dictation.
    shortcut_refusal: Option<&'static str>,
    opened_page: Option<PrivacyPage>,
    live: bool,
    settings: Settings,
    /// Mode when the current dictation started. A later change waits for the next one.
    session_mode: Mode,
    focus_window: u64,
    focus_field: u64,
    focus_pid: i32,
    origin_pid: i32,
    clipboard: String,
    responses: BTreeMap<String, String>,
    store: LocalStore,
    switches: ModeSwitches,
    models: Option<Arc<Mutex<ModelHost>>>,
    insert_job: InsertJob,
    prompt_count: u32,
}

pub struct IdleRecogniser;

impl Recogniser for IdleRecogniser {
    fn transcribe(&mut self, _ctx: &voice_core::TranscribeContext) -> Option<String> {
        // No verified model is loaded. An empty final closes the session without a transcript.
        Some(String::new())
    }
}

impl DesktopShell<SystemClock> {
    /// `data_dir` is chosen by the host. A missing directory leaves stores closed.
    pub fn production(data_dir: Option<&Path>) -> Self {
        let (probes, microphone_prompt, accessibility_prompt, inspected) = live_snapshot(None);
        let samples = SampleSlot::default();
        let models = data_dir.map(|dir| open_models(dir, true));
        let recogniser: Box<dyn Recogniser> = match &models {
            Some(host) => Box::new(SpeechRecogniser::new(Arc::clone(host), samples.clone())),
            None => Box::new(IdleRecogniser),
        };
        let capture = DeviceCapture::production(samples);
        capture.set_granted(probes.microphone == voice_core::Access::Granted);
        let insert_job = InsertJob::production();
        let mut shell = Self::assemble(
            SystemClock,
            probes,
            recogniser,
            CapturePort::Device(capture.clone()),
            Box::new(capture),
            Box::new(NativeInserter::new(insert_job.clone())),
            data_dir,
            true,
            insert_job,
        );
        shell.models = models;
        shell.microphone_prompt = microphone_prompt;
        shell.accessibility_prompt = accessibility_prompt;
        shell.focus_window = inspected.ids.window;
        shell.focus_field = inspected.ids.field;
        shell.focus_pid = inspected.pid;
        shell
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
        let mut shell = Self::assemble(
            FakeClock::new(1_000),
            probes,
            Box::new(recogniser.clone()),
            CapturePort::Memory(capture.clone()),
            Box::new(capture),
            Box::new(MemoryInserter::default()),
            Some(data_dir),
            false,
            InsertJob::default(),
        );
        shell.models = Some(open_models(data_dir, false));
        (shell, recogniser)
    }
}

impl<C: Clock> DesktopShell<C> {
    #[allow(clippy::too_many_arguments)]
    fn assemble(
        clock: C,
        probes: Probes,
        recogniser: Box<dyn Recogniser>,
        capture_port: CapturePort,
        capture: Box<dyn CaptureDevice>,
        inserter: Box<dyn Inserter>,
        data_dir: Option<&Path>,
        live: bool,
        insert_job: InsertJob,
    ) -> Self {
        let mut coordinator = Coordinator::start(clock, capture, inserter, recogniser);
        let store = open_store(data_dir);
        let settings = store
            .settings_path
            .as_deref()
            .map(Settings::open)
            .unwrap_or_default();
        coordinator.set_language(&settings.language);
        Self {
            coordinator,
            capture: capture_port,
            probes,
            microphone_prompt: prompt_from_access(probes.microphone),
            accessibility_prompt: prompt_from_access(probes.accessibility),
            shortcut_trusted: false,
            shortcut_active: true,
            shortcut_refusal: None,
            opened_page: None,
            live,
            session_mode: settings.writing_mode,
            settings,
            focus_window: 1,
            focus_field: 1,
            focus_pid: 0,
            origin_pid: 0,
            clipboard: "CLIPBOARD_KEEP".to_string(),
            responses: BTreeMap::new(),
            store,
            switches: ModeSwitches::default(),
            models: None,
            insert_job,
            prompt_count: 0,
        }
    }

    pub fn set_probes(&mut self, probes: Probes) {
        self.probes = probes;
        self.microphone_prompt = prompt_from_access(probes.microphone);
        self.accessibility_prompt = prompt_from_access(probes.accessibility);
        if let CapturePort::Device(capture) = &self.capture {
            capture.set_granted(probes.microphone == voice_core::Access::Granted);
        }
    }

    pub fn refresh(&mut self) {
        self.refresh_app(None);
    }

    fn refresh_app(&mut self, pid: Option<i32>) {
        if !self.live {
            return;
        }
        let (probes, microphone_prompt, accessibility_prompt, inspected) = live_snapshot(pid);
        self.probes = probes;
        self.microphone_prompt = microphone_prompt;
        self.accessibility_prompt = accessibility_prompt;
        self.focus_window = inspected.ids.window;
        self.focus_field = inspected.ids.field;
        self.focus_pid = inspected.pid;
        if let CapturePort::Device(capture) = &self.capture {
            capture.set_granted(probes.microphone == voice_core::Access::Granted);
        }
    }

    pub fn opens(&self) -> usize {
        match &self.capture {
            CapturePort::Memory(capture) => capture
                .events()
                .iter()
                .filter(|event| matches!(event, CaptureEvent::Open { .. }))
                .count(),
            CapturePort::Device(capture) => capture.opens(),
        }
    }

    pub fn capture_discarded(&self) -> bool {
        match &self.capture {
            CapturePort::Memory(_) => false,
            CapturePort::Device(capture) => capture.discarded(),
        }
    }

    pub fn microphone_prompt(&self) -> PromptState {
        self.microphone_prompt
    }

    pub fn accessibility_prompt(&self) -> PromptState {
        self.accessibility_prompt
    }

    pub fn prompt_count(&self) -> u32 {
        self.prompt_count
    }

    pub fn request_microphone(&mut self) -> PromptState {
        if self.live && self.microphone_prompt == PromptState::Undetermined {
            self.prompt_count = self.prompt_count.saturating_add(1);
            self.microphone_prompt = native::request_microphone();
            self.refresh();
        }
        self.microphone_prompt
    }

    pub fn request_accessibility(&mut self) -> PromptState {
        if self.live && self.accessibility_prompt != PromptState::Granted {
            self.prompt_count = self.prompt_count.saturating_add(1);
            self.accessibility_prompt = native::request_accessibility();
            self.refresh();
        }
        self.accessibility_prompt
    }

    /// The name of the page that holds the grant on this version of macOS.
    pub fn accessibility_page(&self) -> &'static str {
        if native::per_app_accessibility() {
            "System & App Protection Override"
        } else {
            "Accessibility"
        }
    }

    pub fn accessibility_scope(&self) -> &'static str {
        if self.accessibility_prompt != PromptState::Granted {
            "none"
        } else if !self.live || native::controls_every_app() {
            "all"
        } else {
            "selected"
        }
    }

    /// macOS asks once. After a refusal, or a grant left by another build, only System
    /// Settings can change the answer.
    pub fn open_privacy_settings(&mut self, page: PrivacyPage) -> bool {
        self.opened_page = Some(page);
        !self.live || native::open_privacy_settings(page)
    }

    #[cfg(test)]
    pub(crate) fn opened_page(&self) -> Option<PrivacyPage> {
        self.opened_page
    }

    pub fn shortcut(&self) -> &str {
        self.settings.shortcuts.binding()
    }

    pub fn language(&self) -> &str {
        &self.settings.language
    }

    pub fn coordinator_session(&self) -> Option<&voice_core::Session> {
        self.coordinator.session()
    }

    pub fn hold_shortcut(&mut self) -> CommandOutput {
        self.refresh();
        if self.live && !self.model_ready() {
            self.shortcut_refusal = Some("Install a local model first.");
            return CommandOutput::Empty;
        }
        self.note_mode();
        let output = self
            .coordinator
            .request_start(StartIntent::Shortcut, self.gate());
        self.shortcut_refusal = match &output {
            CommandOutput::StartBlocked { reason } => Some(refusal(*reason)),
            _ => None,
        };
        self.note_start(output)
    }

    pub fn confirm_preview(&mut self) -> CommandOutput {
        self.refresh();
        if self.live && !self.model_ready() {
            return CommandOutput::Empty;
        }
        self.note_mode();
        let output = self
            .coordinator
            .request_start(StartIntent::DeliberatePreview, self.gate());
        self.note_start(output)
    }

    pub fn release_shortcut(&mut self) -> CommandOutput {
        self.coordinator.release()
    }

    pub fn cancel(&mut self) -> CommandOutput {
        self.coordinator.cancel()
    }

    pub fn drain_decode(&mut self) {
        while self.coordinator.try_completion() {}
    }

    pub fn phase_name(&self) -> &'static str {
        match self.coordinator.session() {
            Some(session) => match session.phase() {
                voice_core::Phase::Recording => "recording",
                voice_core::Phase::Decoding => "decoding",
                voice_core::Phase::Reviewing | voice_core::Phase::Rewriting => "reviewing",
                voice_core::Phase::Committing => "committing",
            },
            None => "idle",
        }
    }

    pub fn move_focus_within_window(&mut self, field: u64) {
        self.focus_field = field;
    }

    /// A repeated key press must not change the mode of the dictation in progress.
    fn note_mode(&mut self) {
        if self.coordinator.session().is_none() {
            self.session_mode = self.settings.writing_mode;
        }
    }

    pub fn session_mode(&self) -> Mode {
        self.session_mode
    }

    /// The cleaned text, or nothing when cleanup is off or changes no word.
    pub fn candidate_for(&self, original: &str) -> Option<Candidate> {
        if self.session_mode != Mode::Clean {
            return None;
        }
        let text = clean_locally(original);
        if text.is_empty() || original.split_whitespace().eq(text.split_whitespace()) {
            return None;
        }
        let flags = review_candidate(original, &text);
        Some(Candidate { text, flags })
    }

    pub fn review_candidate(&self) -> Option<Candidate> {
        self.coordinator
            .session()
            .and_then(|session| session.accepted_final())
            .and_then(|original| self.candidate_for(original))
    }

    fn variant_text(&self, original: String, variant: Variant) -> Option<String> {
        match variant {
            Variant::Original => Some(original),
            Variant::Candidate => self.candidate_for(&original).map(|found| found.text),
            Variant::Edited(text) => Some(text),
        }
    }

    #[cfg(test)]
    pub fn prepared_insert(&self) -> Option<String> {
        self.insert_job.prepared()
    }

    pub fn accept_insertion(&mut self, variant: Variant) -> &'static str {
        self.restore_origin();
        // The app where the dictation started, even if macOS is slow to bring it to the front.
        self.refresh_app((self.origin_pid > 0).then_some(self.origin_pid));
        match self.coordinator.recheck_focus(self.snapshot()) {
            CommandOutput::Discarded => "discarded",
            CommandOutput::CopyOnly => "TARGET_CHANGED",
            _ => {
                if let Some(text) = self
                    .coordinator
                    .session()
                    .and_then(|session| session.accepted_final())
                    .map(str::to_string)
                    .and_then(|original| self.variant_text(original, variant))
                {
                    self.insert_job
                        .prepare(text, self.origin_pid, self.focus_ids());
                }
                self.coordinator.confirm_write();
                self.insert_job.clear();
                match self.coordinator.session() {
                    None => "written",
                    Some(session) if session.write_blocked() => "WRITE_UNKNOWN",
                    Some(_) => "pending",
                }
            }
        }
    }

    pub fn copy_explicit(&mut self, variant: Variant) -> bool {
        let original = self.coordinator.copy_text();
        match original.and_then(|text| self.variant_text(text, variant)) {
            Some(text) => {
                if self.live {
                    return native::write_pasteboard(&text);
                }
                self.clipboard = text;
                true
            }
            None => false,
        }
    }

    /// Stands in for the pasteboard in tests. A live shell keeps no copy of the text.
    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }

    pub fn persisted(&self) -> String {
        self.settings.body()
    }

    pub fn lock_session(&mut self) {
        self.coordinator.lock();
    }

    pub fn observe_lock(&mut self) {
        if self.live && native::session_locked() {
            self.lock_session();
        }
    }

    pub fn observe_capture_access(&mut self) {
        if !self.live {
            return;
        }
        self.refresh();
        if self.probes.microphone != voice_core::Access::Granted && self.phase_name() == "recording"
        {
            self.coordinator.cancel();
        }
    }

    /// The regular pass of the running app: lock, microphone access, decode, and idle review.
    pub fn tick(&mut self) {
        self.observe_lock();
        self.observe_capture_access();
        self.drain_decode();
        self.coordinator.expire_review();
    }

    /// Whether macOS accepted the shortcut the host tried to listen for.
    pub fn set_shortcut_active(&mut self, active: bool) {
        self.shortcut_active = active;
    }

    pub fn shortcut_notice(&self) -> Option<&'static str> {
        if self.shortcut_active {
            self.shortcut_refusal
        } else {
            Some("macOS did not accept this shortcut. Another app may use it. Choose another one in Settings.")
        }
    }

    /// True once each time Accessibility becomes granted. macOS refuses the shortcut listener
    /// before that, so the host has to start it again. A dictation in progress is not disturbed.
    pub fn take_shortcut_restart(&mut self) -> bool {
        if self.accessibility_prompt != PromptState::Granted {
            self.shortcut_trusted = false;
            return false;
        }
        if self.shortcut_trusted || self.phase_name() != "idle" {
            return false;
        }
        self.shortcut_trusted = true;
        true
    }

    pub fn keep_review(&mut self) {
        self.coordinator.keep_review();
    }

    /// Everything the host still holds, for checks that dictated text is gone.
    #[cfg(test)]
    pub(crate) fn held_text(&self) -> String {
        format!(
            "{:?} {:?} {:?} {}",
            self.responses,
            self.coordinator.state(),
            self.coordinator.audit(),
            self.insert_job.holds_text()
        )
    }

    fn note_start(&mut self, output: CommandOutput) -> CommandOutput {
        if matches!(output, CommandOutput::Empty) {
            let snapshot = self.snapshot();
            self.origin_pid = self.focus_pid;
            self.coordinator.bind_focus(snapshot);
            if let CapturePort::Device(capture) = &self.capture {
                if capture.failed() {
                    self.coordinator.cancel();
                }
            }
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

    fn focus_ids(&self) -> FocusIds {
        FocusIds {
            window: self.focus_window,
            field: self.focus_field,
        }
    }

    fn restore_origin(&mut self) {
        if !self.live || self.origin_pid <= 0 {
            return;
        }
        if native::is_frontmost(self.origin_pid) {
            return;
        }
        if !native::restore_frontmost(self.origin_pid) {
            return;
        }
        for _ in 0..20 {
            if native::is_frontmost(self.origin_pid) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    pub fn configure(&mut self, language: &str, shortcut: &str) -> Result<(), ShellConfigError> {
        if !is_language(language) {
            return Err(ShellConfigError::Language);
        }
        configure_shortcut(&mut self.settings.shortcuts, shortcut)
            .map_err(ShellConfigError::Shortcut)?;
        self.settings.language = language.to_string();
        self.coordinator.set_language(language);
        self.save_settings()
    }

    /// The change already applies to this session when the write fails.
    fn save_settings(&self) -> Result<(), ShellConfigError> {
        self.store
            .settings_path
            .as_deref()
            .and_then(|path| self.settings.save(path).ok())
            .ok_or(ShellConfigError::NotSaved)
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
        self.settings.writing_mode
    }

    pub fn wider_use(&self) -> bool {
        held_out_plan(self.settings.writing_mode).wider_use_enabled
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

    pub fn live_session(&self) -> bool {
        self.live
    }

    pub fn model_ready(&self) -> bool {
        self.active_model().is_some()
    }

    pub fn active_model(&self) -> Option<ModelId> {
        self.models
            .as_ref()
            .and_then(|host| host.lock().ok())
            .and_then(|host| host.active())
    }

    /// Ends the session and frees the speech model before the process exits. Returns false when a
    /// decode still holds the model after `wait`.
    pub fn close_models(&mut self, wait: Duration) -> bool {
        self.coordinator.cancel();
        let Some(models) = &self.models else {
            return true;
        };
        let started = Instant::now();
        loop {
            match models.try_lock() {
                Ok(mut host) => {
                    host.close();
                    return true;
                }
                Err(TryLockError::Poisoned(_)) => return false,
                Err(TryLockError::WouldBlock) if started.elapsed() >= wait => return false,
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn use_models(&mut self, host: ModelHost) -> Arc<Mutex<ModelHost>> {
        Arc::clone(self.models.insert(Arc::new(Mutex::new(host))))
    }

    pub fn install_model(&mut self, model: &str, consent: bool) -> Result<(), &'static str> {
        if !consent {
            return Err("CONSENT_REQUIRED");
        }
        let Some(host) = &self.models else {
            return Err("MODEL_MISSING");
        };
        let Ok(mut host) = host.lock() else {
            return Err("MODEL_LOAD");
        };
        let Some(model) = ModelId::parse(model) else {
            return Err("INVALID_PAYLOAD");
        };
        host.install(model, true).map_err(host_code)?;
        drop(host);
        self.settings.model = model;
        self.save_settings().map_err(|_| "SETTINGS_NOT_SAVED")
    }

    pub fn set_writing_mode(&mut self, mode: Mode) -> Result<(), ShellConfigError> {
        self.settings.writing_mode = mode;
        self.save_settings()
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
        let foundation = self.foundation_status();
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
            foundation,
        })
    }

    pub fn foundation_status(&mut self) -> FoundationStatus {
        let now_ms = self.coordinator.clock_mut().now_ms();
        let env_profile = if self.live {
            std::env::var("AWS_PROFILE").ok()
        } else {
            None
        };
        let config_text = if self.live { host_aws_config() } else { None };
        let discovered = discover_profile_name(env_profile.as_deref(), config_text.as_deref());
        let path = self
            .store
            .foundation_path
            .clone()
            .unwrap_or_else(|| PathBuf::from("cloud-foundation.txt"));
        load_foundation(&path, discovered.as_deref(), now_ms).status()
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

fn open_models(data_dir: &Path, allow_download: bool) -> Arc<Mutex<ModelHost>> {
    let preferred = Settings::open(&Settings::path(data_dir)).model;
    Arc::new(Mutex::new(ModelHost::open(
        data_dir,
        preferred,
        allow_download,
    )))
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
        foundation_path: Some(dir.join("cloud-foundation.txt")),
        settings_path: Some(Settings::path(dir)),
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
            foundation_path: None,
            settings_path: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellConfigError {
    Language,
    Shortcut(ShortcutError),
    NotSaved,
}

fn host_aws_config() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home).join(".aws/config");
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 16_384 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn refusal(reason: StartBlock) -> &'static str {
    match reason {
        StartBlock::MicrophoneDenied => "Microphone access is off.",
        StartBlock::SecureField => "Password fields are blocked.",
        StartBlock::ExcludedApp => "That app is excluded.",
        StartBlock::AccessibilityDenied => "Accessibility access is off.",
        StartBlock::NeedsDeliberatePreview => {
            "VoxDraft could not find an empty cursor in a text field it may read. Allow that app, click inside its text, and select nothing."
        }
    }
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
