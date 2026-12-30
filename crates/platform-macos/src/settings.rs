use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use speech_engine::ModelId;
use writing_engine::Mode;

use crate::shortcut::{configure_shortcut, ShortcutBook};

const LIMIT: u64 = 4_096;

/// Preferences kept between launches. No speech, transcript, or target data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub language: String,
    pub shortcuts: ShortcutBook,
    pub writing_mode: Mode,
    /// The model the user last activated. Another one can be active when its file fails.
    pub model: ModelId,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "es".to_string(),
            shortcuts: ShortcutBook::default(),
            writing_mode: Mode::Raw,
            model: ModelId::Base,
        }
    }
}

impl Settings {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("settings.json")
    }

    /// Each field is checked again on read. A missing or invalid one keeps its default.
    pub fn open(path: &Path) -> Self {
        let mut settings = Self::default();
        let small_file = fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LIMIT);
        if !small_file {
            return settings;
        }
        let Some(value) = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        else {
            return settings;
        };
        if let Some(language) = value["language"].as_str().filter(|name| is_language(name)) {
            settings.language = language.to_string();
        }
        if let Some(shortcut) = value["shortcut"].as_str() {
            // A refused binding leaves the default in the book.
            let _ = configure_shortcut(&mut settings.shortcuts, shortcut);
        }
        if value["writingMode"] == "clean" {
            settings.writing_mode = Mode::Clean;
        }
        if let Some(model) = value["model"].as_str().and_then(ModelId::parse) {
            settings.model = model;
        }
        settings
    }

    /// Replaces the file in one step, so an interrupted save keeps the previous one.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let staged = path.with_extension("json.partial");
        fs::write(&staged, self.body())?;
        fs::rename(&staged, path).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }

    /// Extended modes are not kept. They stay off until the user enables them again.
    pub fn body(&self) -> String {
        let mode = match self.writing_mode {
            Mode::Clean => "clean",
            _ => "raw",
        };
        json!({
            "v": 1,
            "language": self.language,
            "shortcut": self.shortcuts.binding(),
            "writingMode": mode,
            "model": self.model.as_str(),
        })
        .to_string()
    }
}

pub fn is_language(value: &str) -> bool {
    matches!(value, "en" | "es")
}
