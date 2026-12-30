use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use speech_engine::{sha256, InstallError, Installer, Language, LocalModel, ModelId, Pin, Timing};

struct RecordingModel {
    fail_load: bool,
    loads: std::sync::Arc<AtomicU64>,
}

impl LocalModel for RecordingModel {
    fn load(&mut self, _model: ModelId, bytes: &[u8]) -> Result<(), speech_engine::LoadError> {
        self.loads.fetch_add(1, Ordering::Relaxed);
        if self.fail_load || bytes.is_empty() {
            Err(speech_engine::LoadError)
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

fn root() -> std::path::PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "voxdraft-model-{}-{}-{}",
        std::process::id(),
        tick,
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn interrupted_and_tampered_installs_keep_the_verified_model() {
    let directory = root();
    let verified = b"verified-base".to_vec();
    let replacement = b"verified-small".to_vec();
    let mut pins = BTreeMap::new();
    pins.insert(ModelId::Base, pin_of(&verified));
    pins.insert(ModelId::Small, pin_of(&replacement));
    let mut installer = Installer::new(
        &directory,
        pins,
        RecordingModel {
            fail_load: false,
            loads: Arc::new(AtomicU64::new(0)),
        },
    );
    installer
        .begin(ModelId::Base, true, &verified)
        .expect("first model");
    assert_eq!(installer.active(), Some(ModelId::Base));

    installer.interrupt();
    let interrupted = installer.begin(ModelId::Small, true, &replacement);
    assert_eq!(interrupted, Err(InstallError::Interrupted));
    assert_eq!(installer.active(), Some(ModelId::Base));
    assert!(!directory.join("staging-small.partial").exists());

    let mut tampered = replacement.clone();
    tampered[0] ^= 0xff;
    let rejected = installer.begin(ModelId::Small, true, &tampered);
    assert_eq!(rejected, Err(InstallError::DigestMismatch));
    assert_eq!(installer.active(), Some(ModelId::Base));
    let stored = fs::read(speech_engine::active_file(&directory, ModelId::Base)).unwrap();
    assert_eq!(stored, verified);
}

#[test]
fn load_uses_the_local_file_and_forwards_both_languages() {
    let directory = root();
    let verified = b"offline-model".to_vec();
    let mut pins = BTreeMap::new();
    pins.insert(ModelId::Base, pin_of(&verified));
    let loads = Arc::new(AtomicU64::new(0));
    let mut installer = Installer::new(
        directory,
        pins,
        RecordingModel {
            fail_load: false,
            loads: Arc::clone(&loads),
        },
    );
    assert_eq!(
        installer.begin(ModelId::Base, false, &verified),
        Err(InstallError::ConsentRequired)
    );
    installer
        .begin(ModelId::Base, true, &verified)
        .expect("install");
    let spanish = installer
        .transcribe_final(&[0.2, 0.2], Language::Es)
        .unwrap();
    let english = installer
        .transcribe_final(&[0.2, 0.2], Language::En)
        .unwrap();
    assert_eq!(spanish.as_deref(), Some("es"));
    assert_eq!(english.as_deref(), Some("en"));
    assert_eq!(loads.load(Ordering::Relaxed), 1);
    assert_eq!(installer.languages(), &[Language::Es, Language::En]);
    let silent = installer
        .transcribe_final(&[0.0, 0.0], Language::Es)
        .unwrap();
    assert_eq!(silent, None);
}

#[test]
fn timings_stay_separate_and_the_pilot_is_not_claimed() {
    let mut pilot = speech_engine::Pilot::default();
    assert!(pilot.pending());
    assert!(speech_engine::pilot_pending());
    pilot.base = Some(Timing {
        cold_load_ms: 11,
        warm_decode_ms: 22,
        peak_memory_bytes: 33,
        release_to_preview_ms: 44,
    });
    pilot.small = Some(Timing {
        cold_load_ms: 55,
        warm_decode_ms: 66,
        peak_memory_bytes: 77,
        release_to_preview_ms: 88,
    });
    assert_ne!(pilot.base, pilot.small);
    let (source, size, destination) = speech_engine::catalogue_label(ModelId::Base);
    assert_eq!(source, "https://huggingface.co/ggerganov/whisper.cpp");
    assert_eq!(size, "148 MB");
    assert_eq!(destination, "models/ggml-base.bin");
}

#[test]
fn published_pins_match_the_recorded_files() {
    let pins = speech_engine::published_pins();
    let base = pins.get(&ModelId::Base).copied().expect("base pin");
    let small = pins.get(&ModelId::Small).copied().expect("small pin");
    assert_eq!(base.size, speech_engine::BASE_BYTES);
    assert_eq!(small.size, speech_engine::SMALL_BYTES);
    assert_eq!(
        speech_engine::digest_hex(&base.digest),
        "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe"
    );
    assert_eq!(
        speech_engine::digest_hex(&small.digest),
        "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b"
    );
    assert_eq!(speech_engine::source_file(ModelId::Base), "ggml-base.bin");
    assert!(speech_engine::source_url(ModelId::Small).starts_with("https://huggingface.co/"));
}

#[test]
fn blank_or_tagged_silence_is_not_a_transcript() {
    assert_eq!(speech_engine::spoken_transcript(""), None);
    assert_eq!(speech_engine::spoken_transcript("   "), None);
    assert_eq!(speech_engine::spoken_transcript("[BLANK_AUDIO]"), None);
    assert_eq!(speech_engine::spoken_transcript("[Música]"), None);
    assert_eq!(
        speech_engine::spoken_transcript(" No borres nada. "),
        Some("No borres nada.".to_string())
    );
}

#[test]
fn manifest_does_not_pull_a_network_client() {
    let manifest = include_str!("../Cargo.toml");
    let lowered = manifest.to_ascii_lowercase();
    assert!(!lowered.contains("reqwest"));
    assert!(!lowered.contains("hyper"));
    assert!(!lowered.contains("aws"));
}
