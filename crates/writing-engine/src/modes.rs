use crate::clean::clean_locally;
use crate::dictionary::{apply_terms, Dictionary};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Raw,
    Clean,
    Professional,
    Translate,
    Developer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModeSwitches {
    pub professional: bool,
    pub translate: bool,
    pub developer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModePreview {
    pub mode: Mode,
    pub original: String,
    pub candidate: Option<String>,
    pub enabled: bool,
    pub wider_use: bool,
    pub writes: u32,
}

pub fn preview_mode(
    mode: Mode,
    text: &str,
    dictionary: &Dictionary,
    switches: ModeSwitches,
) -> ModePreview {
    let wider_use = matches!(mode, Mode::Raw | Mode::Clean);
    let disabled = ModePreview {
        mode,
        original: text.to_string(),
        candidate: None,
        enabled: false,
        wider_use,
        writes: 0,
    };
    match mode {
        Mode::Raw => ModePreview {
            candidate: Some(text.to_string()),
            enabled: true,
            ..disabled
        },
        Mode::Clean => ModePreview {
            candidate: Some(clean_locally(text)),
            enabled: true,
            ..disabled
        },
        Mode::Professional if switches.professional => ModePreview {
            candidate: professional_preview(text),
            enabled: true,
            ..disabled
        },
        Mode::Translate if switches.translate => ModePreview {
            candidate: Some(translate_preview(text)),
            enabled: true,
            ..disabled
        },
        Mode::Developer if switches.developer => ModePreview {
            candidate: Some(apply_terms(text, dictionary)),
            enabled: true,
            ..disabled
        },
        Mode::Professional | Mode::Translate | Mode::Developer => disabled,
    }
}

fn professional_preview(text: &str) -> Option<String> {
    let trimmed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut characters = trimmed.chars();
    let first = characters.next()?;
    let mut candidate = first.to_uppercase().collect::<String>();
    candidate.push_str(characters.as_str());
    if !candidate.ends_with(['.', '?', '!']) {
        candidate.push('.');
    }
    if crate::review::adds_commitment(text, &candidate) {
        return None;
    }
    Some(candidate)
}

fn translate_preview(text: &str) -> String {
    text.split_whitespace()
        .map(translate_token)
        .collect::<Vec<_>>()
        .join(" ")
}

fn translate_token(word: &str) -> String {
    if word.contains('_') || word.chars().any(|character| character.is_ascii_digit()) {
        return word.to_string();
    }
    let key = word
        .trim_matches(|character: char| !character.is_ascii_alphanumeric())
        .to_ascii_lowercase();
    match key.as_str() {
        "traduce" => "Translate".to_string(),
        "el" => "the".to_string(),
        "campo" => "field".to_string(),
        _ => word.to_string(),
    }
}
