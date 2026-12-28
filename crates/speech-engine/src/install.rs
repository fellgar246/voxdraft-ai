use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use audio_engine::speech_present;

use crate::digest::sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModelId {
    Base,
    Small,
}

impl ModelId {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "base" => Some(Self::Base),
            "small" => Some(Self::Small),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Small => "small",
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Base => "active-base.bin",
            Self::Small => "active-small.bin",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Es,
    En,
}

impl Language {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "es" => Some(Self::Es),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Es => "es",
            Self::En => "en",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    pub digest: [u8; 32],
    pub size: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    pub cold_load_ms: u64,
    pub warm_decode_ms: u64,
    pub peak_memory_bytes: u64,
    pub release_to_preview_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pilot {
    pub base: Option<Timing>,
    pub small: Option<Timing>,
    pub clips_recorded: u8,
}

impl Pilot {
    pub fn pending(&self) -> bool {
        self.clips_recorded < 10
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallError {
    ConsentRequired,
    Unpinned,
    DigestMismatch,
    Interrupted,
    LoadFailed,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadError;

pub trait LocalModel {
    fn load(&mut self, model: ModelId, bytes: &[u8]) -> Result<(), LoadError>;
    fn transcribe(&mut self, samples: &[f32], language: Language) -> Option<String>;
    /// Frees the loaded model. A later `load` may bring one back.
    fn unload(&mut self);
}

struct Staged {
    model: ModelId,
    path: PathBuf,
    bytes: Vec<u8>,
}

pub struct Installer<M: LocalModel> {
    root: PathBuf,
    pins: BTreeMap<ModelId, Pin>,
    active: Option<ModelId>,
    loaded: bool,
    interrupted: bool,
    model: M,
    timings: BTreeMap<ModelId, Timing>,
    languages: Vec<Language>,
}

impl<M: LocalModel> Installer<M> {
    pub fn new(root: impl Into<PathBuf>, pins: BTreeMap<ModelId, Pin>, model: M) -> Self {
        let root = root.into();
        let _ = fs::create_dir_all(&root);
        Self {
            root,
            pins,
            active: None,
            loaded: false,
            interrupted: false,
            model,
            timings: BTreeMap::new(),
            languages: Vec::new(),
        }
    }

    pub fn active(&self) -> Option<ModelId> {
        self.active
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reloads a previously activated file when its digest still matches the pin.
    pub fn reopen(&mut self, model: ModelId) -> Result<(), InstallError> {
        let Some(pin) = self.pins.get(&model).copied() else {
            return Err(InstallError::Unpinned);
        };
        let path = self.root.join(model.file_name());
        let bytes = fs::read(&path).map_err(|_| InstallError::Missing)?;
        if bytes.len() as u64 != pin.size || sha256(&bytes) != pin.digest {
            return Err(InstallError::DigestMismatch);
        }
        self.model
            .load(model, &bytes)
            .map_err(|_| InstallError::LoadFailed)?;
        self.active = Some(model);
        self.loaded = true;
        Ok(())
    }

    /// Frees the model in memory. The verified file stays for the next `reopen`.
    pub fn close(&mut self) {
        self.model.unload();
        self.active = None;
        self.loaded = false;
    }

    pub fn languages(&self) -> &[Language] {
        &self.languages
    }

    pub fn timing(&self, model: ModelId) -> Option<Timing> {
        self.timings.get(&model).copied()
    }

    pub fn interrupt(&mut self) {
        self.interrupted = true;
    }

    pub fn begin(
        &mut self,
        model: ModelId,
        consent: bool,
        bytes: &[u8],
    ) -> Result<(), InstallError> {
        if !consent {
            return Err(InstallError::ConsentRequired);
        }
        let Some(pin) = self.pins.get(&model).copied() else {
            return Err(InstallError::Unpinned);
        };
        if bytes.len() as u64 != pin.size || sha256(bytes) != pin.digest {
            return Err(InstallError::DigestMismatch);
        }
        let path = self
            .root
            .join(format!("staging-{}.partial", model.as_str()));
        fs::write(&path, bytes).map_err(|_| InstallError::LoadFailed)?;
        if self.interrupted {
            let _ = fs::remove_file(&path);
            return Err(InstallError::Interrupted);
        }
        let staged = Staged {
            model,
            path,
            bytes: bytes.to_vec(),
        };
        self.activate(staged)
    }

    pub fn note_release_to_preview(&mut self, model: ModelId, elapsed_ms: u64) {
        let timing = self.timings.entry(model).or_default();
        timing.release_to_preview_ms = elapsed_ms;
    }

    /// Forwards the explicit language to the model already held in memory.
    /// An empty or silent buffer does not become text.
    pub fn transcribe_final(
        &mut self,
        samples: &[f32],
        language: Language,
    ) -> Result<Option<String>, InstallError> {
        let Some(active) = self.active else {
            return Err(InstallError::Missing);
        };
        let started = std::time::Instant::now();
        if !self.loaded {
            let bytes =
                fs::read(self.root.join(active.file_name())).map_err(|_| InstallError::Missing)?;
            self.model
                .load(active, &bytes)
                .map_err(|_| InstallError::LoadFailed)?;
            self.loaded = true;
        }
        let cold = started.elapsed().as_millis() as u64;
        let memory = samples.len() as u64 * 4;
        if !speech_present(samples) {
            self.store_timing(active, cold, 0, memory);
            return Ok(None);
        }
        let decode_started = std::time::Instant::now();
        self.languages.push(language);
        let text = self.model.transcribe(samples, language);
        let warm = decode_started.elapsed().as_millis() as u64;
        self.store_timing(active, cold, warm, memory);
        Ok(text)
    }

    fn activate(&mut self, staged: Staged) -> Result<(), InstallError> {
        if self.interrupted {
            let _ = fs::remove_file(&staged.path);
            return Err(InstallError::Interrupted);
        }
        if self.model.load(staged.model, &staged.bytes).is_err() {
            let _ = fs::remove_file(&staged.path);
            return Err(InstallError::LoadFailed);
        }
        let active_path = self.root.join(staged.model.file_name());
        let previous = self
            .root
            .join(format!("previous-{}.bin", staged.model.as_str()));
        if active_path.exists() {
            let _ = fs::remove_file(&previous);
            fs::rename(&active_path, &previous).map_err(|_| InstallError::LoadFailed)?;
        }
        if fs::rename(&staged.path, &active_path).is_err() {
            if previous.exists() {
                let _ = fs::rename(&previous, &active_path);
            }
            let _ = fs::remove_file(&staged.path);
            return Err(InstallError::LoadFailed);
        }
        self.active = Some(staged.model);
        self.loaded = true;
        self.interrupted = false;
        Ok(())
    }

    fn store_timing(
        &mut self,
        model: ModelId,
        cold_load_ms: u64,
        warm_decode_ms: u64,
        peak_memory_bytes: u64,
    ) {
        let timing = self.timings.entry(model).or_default();
        timing.cold_load_ms = cold_load_ms;
        timing.warm_decode_ms = warm_decode_ms;
        timing.peak_memory_bytes = peak_memory_bytes;
    }
}

pub fn catalogue_label(model: ModelId) -> (&'static str, &'static str, &'static str) {
    match model {
        ModelId::Base => (
            "https://huggingface.co/ggerganov/whisper.cpp",
            "148 MB",
            "models/ggml-base.bin",
        ),
        ModelId::Small => (
            "https://huggingface.co/ggerganov/whisper.cpp",
            "488 MB",
            "models/ggml-small.bin",
        ),
    }
}

pub fn active_file(root: &Path, model: ModelId) -> PathBuf {
    root.join(model.file_name())
}
