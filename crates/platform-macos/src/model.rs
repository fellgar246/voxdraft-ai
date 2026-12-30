use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use speech_engine::{
    published_pins, source_file, source_url, InstallError, Installer, Language, LoadError,
    LocalModel, ModelId, Pin,
};
use voice_core::{Recogniser, TranscribeContext};

#[cfg(feature = "whisper")]
use speech_engine::WhisperRuntime;

#[derive(Clone, Default)]
pub struct SampleSlot {
    inner: Arc<Mutex<Vec<f32>>>,
}

impl SampleSlot {
    pub fn store(&self, samples: Vec<f32>) {
        if let Ok(mut slot) = self.inner.lock() {
            *slot = samples;
        }
    }

    pub fn take(&self) -> Vec<f32> {
        self.inner
            .lock()
            .map(|mut slot| std::mem::take(&mut *slot))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostError {
    ConsentRequired,
    Missing,
    DigestMismatch,
    Interrupted,
    LoadFailed,
    DownloadFailed,
    Unpinned,
}

struct BoxedModel(Box<dyn LocalModel + Send>);

impl LocalModel for BoxedModel {
    fn load(&mut self, model: ModelId, bytes: &[u8]) -> Result<(), LoadError> {
        self.0.load(model, bytes)
    }

    fn transcribe(&mut self, samples: &[f32], language: Language) -> Option<String> {
        self.0.transcribe(samples, language)
    }

    fn unload(&mut self) {
        self.0.unload();
    }
}

pub struct ModelHost {
    installer: Installer<BoxedModel>,
    models_dir: PathBuf,
    allow_download: bool,
}

impl ModelHost {
    pub fn open(data_dir: &Path, preferred: ModelId, allow_download: bool) -> Self {
        Self::open_with(
            data_dir,
            published_pins(),
            Box::new(RuntimeModel::new()),
            preferred,
            allow_download,
        )
    }

    /// Loads the preferred model, or the other one when that file is missing or invalid.
    pub fn open_with(
        data_dir: &Path,
        pins: BTreeMap<ModelId, Pin>,
        model: Box<dyn LocalModel + Send>,
        preferred: ModelId,
        allow_download: bool,
    ) -> Self {
        let models_dir = data_dir.join("models");
        let _ = fs::create_dir_all(&models_dir);
        let mut installer = Installer::new(models_dir.clone(), pins, BoxedModel(model));
        if installer.reopen(preferred).is_err() {
            let other = match preferred {
                ModelId::Base => ModelId::Small,
                ModelId::Small => ModelId::Base,
            };
            let _ = installer.reopen(other);
        }
        Self {
            installer,
            models_dir,
            allow_download,
        }
    }

    pub fn active(&self) -> Option<ModelId> {
        self.installer.active()
    }

    /// The graphics device aborts the process when it is destroyed before the model.
    pub fn close(&mut self) {
        self.installer.close();
    }

    pub fn install(&mut self, model: ModelId, consent: bool) -> Result<(), HostError> {
        if !consent {
            return Err(HostError::ConsentRequired);
        }
        let path = self.models_dir.join(source_file(model));
        let mut downloaded = false;
        if !path.exists() {
            if !self.allow_download {
                return Err(HostError::Missing);
            }
            let bytes = download_pinned(model)?;
            fs::write(&path, bytes).map_err(|_| HostError::DownloadFailed)?;
            downloaded = true;
        }
        let bytes = fs::read(&path).map_err(|_| HostError::Missing)?;
        match self.installer.begin(model, true, &bytes) {
            Ok(()) => Ok(()),
            Err(error) => {
                if downloaded {
                    let _ = fs::remove_file(&path);
                }
                Err(HostError::from_install(error))
            }
        }
    }

    pub fn transcribe(&mut self, samples: &[f32], language: Language) -> Option<String> {
        self.installer
            .transcribe_final(samples, language)
            .ok()
            .flatten()
    }
}

impl HostError {
    fn from_install(error: InstallError) -> Self {
        match error {
            InstallError::ConsentRequired => Self::ConsentRequired,
            InstallError::Unpinned => Self::Unpinned,
            InstallError::DigestMismatch => Self::DigestMismatch,
            InstallError::Interrupted => Self::Interrupted,
            InstallError::LoadFailed => Self::LoadFailed,
            InstallError::Missing => Self::Missing,
        }
    }
}

pub struct SpeechRecogniser {
    host: Arc<Mutex<ModelHost>>,
    samples: SampleSlot,
}

impl SpeechRecogniser {
    pub fn new(host: Arc<Mutex<ModelHost>>, samples: SampleSlot) -> Self {
        Self { host, samples }
    }
}

impl Recogniser for SpeechRecogniser {
    fn transcribe(&mut self, ctx: &TranscribeContext) -> Option<String> {
        let samples = self.samples.take();
        if ctx.cancel.is_cancelled() {
            return Some(String::new());
        }
        let language = Language::parse(&ctx.language).unwrap_or(Language::Es);
        let Ok(mut host) = self.host.lock() else {
            return Some(String::new());
        };
        Some(host.transcribe(&samples, language).unwrap_or_default())
    }
}

fn download_pinned(model: ModelId) -> Result<Vec<u8>, HostError> {
    let url = source_url(model);
    if !url.starts_with("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/") {
        return Err(HostError::DownloadFailed);
    }
    let pin = published_pins()
        .get(&model)
        .copied()
        .ok_or(HostError::Unpinned)?;
    let agent = ureq::AgentBuilder::new()
        .https_only(true)
        .timeout(Duration::from_secs(300))
        .build();
    let response = agent
        .get(url)
        .call()
        .map_err(|_| HostError::DownloadFailed)?;
    let mut reader = response.into_reader().take(pin.size.saturating_add(1));
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|_| HostError::DownloadFailed)?;
    if bytes.len() as u64 != pin.size {
        return Err(HostError::DigestMismatch);
    }
    Ok(bytes)
}

enum RuntimeModel {
    #[cfg(feature = "whisper")]
    Whisper(WhisperRuntime),
    #[cfg(not(feature = "whisper"))]
    Unavailable,
}

impl RuntimeModel {
    fn new() -> Self {
        #[cfg(feature = "whisper")]
        {
            Self::Whisper(WhisperRuntime::new())
        }
        #[cfg(not(feature = "whisper"))]
        {
            Self::Unavailable
        }
    }
}

impl LocalModel for RuntimeModel {
    fn load(&mut self, model: ModelId, bytes: &[u8]) -> Result<(), LoadError> {
        match self {
            #[cfg(feature = "whisper")]
            Self::Whisper(runtime) => runtime.load(model, bytes),
            #[cfg(not(feature = "whisper"))]
            Self::Unavailable => {
                let _ = (model, bytes);
                Err(LoadError)
            }
        }
    }

    fn transcribe(&mut self, samples: &[f32], language: Language) -> Option<String> {
        match self {
            #[cfg(feature = "whisper")]
            Self::Whisper(runtime) => runtime.transcribe(samples, language),
            #[cfg(not(feature = "whisper"))]
            Self::Unavailable => {
                let _ = (samples, language);
                None
            }
        }
    }

    fn unload(&mut self) {
        match self {
            #[cfg(feature = "whisper")]
            Self::Whisper(runtime) => runtime.unload(),
            #[cfg(not(feature = "whisper"))]
            Self::Unavailable => {}
        }
    }
}

pub fn host_code(error: HostError) -> &'static str {
    match error {
        HostError::ConsentRequired => "CONSENT_REQUIRED",
        HostError::Missing => "MODEL_MISSING",
        HostError::DigestMismatch => "MODEL_DIGEST",
        HostError::Interrupted => "MODEL_INTERRUPTED",
        HostError::LoadFailed => "MODEL_LOAD",
        HostError::DownloadFailed => "MODEL_DOWNLOAD",
        HostError::Unpinned => "MODEL_UNPINNED",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use speech_engine::sha256;

    struct RecordingModel;

    impl LocalModel for RecordingModel {
        fn load(&mut self, _model: ModelId, bytes: &[u8]) -> Result<(), LoadError> {
            if bytes.is_empty() {
                Err(LoadError)
            } else {
                Ok(())
            }
        }

        fn transcribe(&mut self, _samples: &[f32], language: Language) -> Option<String> {
            Some(language.as_str().to_string())
        }

        fn unload(&mut self) {}
    }

    fn pin_of(bytes: &[u8]) -> Pin {
        Pin {
            digest: sha256(bytes),
            size: bytes.len() as u64,
        }
    }

    fn root() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "voxdraft-host-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// A host over two small fixture files instead of the published weights.
    pub(crate) fn fixture_host(data_dir: &Path, preferred: ModelId) -> ModelHost {
        let models = data_dir.join("models");
        fs::create_dir_all(&models).unwrap();
        let mut pins = BTreeMap::new();
        for (model, bytes) in [
            (ModelId::Base, b"fixture-base".as_slice()),
            (ModelId::Small, b"fixture-small".as_slice()),
        ] {
            pins.insert(model, pin_of(bytes));
            fs::write(models.join(source_file(model)), bytes).unwrap();
        }
        ModelHost::open_with(data_dir, pins, Box::new(RecordingModel), preferred, false)
    }

    #[test]
    fn the_preferred_model_opens_first_and_the_other_one_is_the_fallback() {
        let directory = root();
        let mut host = fixture_host(&directory, ModelId::Small);
        assert_eq!(host.active(), None);
        host.install(ModelId::Base, true).unwrap();
        host.install(ModelId::Small, true).unwrap();
        for preferred in [ModelId::Base, ModelId::Small] {
            let reopened = fixture_host(&directory, preferred);
            assert_eq!(reopened.active(), Some(preferred));
        }
        fs::write(directory.join("models/active-small.bin"), b"damaged").unwrap();
        let fallback = fixture_host(&directory, ModelId::Small);
        assert_eq!(fallback.active(), Some(ModelId::Base));
    }

    #[test]
    fn a_verified_fixture_activates_and_a_tampered_file_does_not() {
        let directory = root();
        let verified = b"verified-base-fixture".to_vec();
        let mut pins = BTreeMap::new();
        pins.insert(ModelId::Base, pin_of(&verified));
        let models = directory.join("models");
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join("ggml-base.bin"), &verified).unwrap();
        let mut host = ModelHost::open_with(
            &directory,
            pins.clone(),
            Box::new(RecordingModel),
            ModelId::Base,
            false,
        );
        host.install(ModelId::Base, true).expect("verified file");
        assert_eq!(host.active(), Some(ModelId::Base));

        let mut tampered = verified.clone();
        tampered[0] ^= 0xff;
        fs::write(models.join("ggml-base.bin"), &tampered).unwrap();
        assert_eq!(
            host.install(ModelId::Base, true),
            Err(HostError::DigestMismatch)
        );
        assert_eq!(host.active(), Some(ModelId::Base));
        assert_eq!(
            host.transcribe(&[0.2, 0.2], Language::Es).as_deref(),
            Some("es")
        );
        assert_eq!(host.transcribe(&[0.0, 0.0], Language::En), None);
    }

    #[test]
    fn a_missing_file_is_not_downloaded_when_download_is_off() {
        let directory = root();
        let mut host = ModelHost::open(&directory, ModelId::Base, false);
        assert_eq!(
            host.install(ModelId::Base, false),
            Err(HostError::ConsentRequired)
        );
        assert_eq!(host.install(ModelId::Small, true), Err(HostError::Missing));
        assert_eq!(host.active(), None);
    }
}
