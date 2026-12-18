use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dictionary {
    entries: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictionaryError {
    Empty,
    Duplicate,
    Missing,
    Unavailable,
    Rejected,
}

impl Dictionary {
    pub fn open(path: &Path) -> Result<Self, DictionaryError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return Err(DictionaryError::Unavailable),
        };
        let mut dictionary = Self::default();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let Some((phrase, replacement)) = line.split_once('\t') else {
                return Err(DictionaryError::Unavailable);
            };
            dictionary
                .entries
                .push((phrase.to_string(), replacement.to_string()));
        }
        Ok(dictionary)
    }

    pub fn save(&self, path: &Path) -> Result<(), DictionaryError> {
        let mut body = String::new();
        for (phrase, replacement) in &self.entries {
            body.push_str(phrase);
            body.push('\t');
            body.push_str(replacement);
            body.push('\n');
        }
        fs::write(path, body).map_err(|_| DictionaryError::Unavailable)
    }

    pub fn add(&mut self, phrase: &str, replacement: &str) -> Result<(), DictionaryError> {
        let phrase = normalize_phrase(phrase)?;
        let replacement = require_text(replacement)?;
        if self.entries.iter().any(|(existing, _)| existing == &phrase) {
            return Err(DictionaryError::Duplicate);
        }
        self.entries.push((phrase, replacement));
        Ok(())
    }

    pub fn edit(&mut self, phrase: &str, replacement: &str) -> Result<(), DictionaryError> {
        let phrase = normalize_phrase(phrase)?;
        let replacement = require_text(replacement)?;
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|(existing, _)| existing == &phrase)
        else {
            return Err(DictionaryError::Missing);
        };
        entry.1 = replacement;
        Ok(())
    }

    pub fn remove(&mut self, phrase: &str) -> Result<(), DictionaryError> {
        let phrase = normalize_phrase(phrase)?;
        let before = self.entries.len();
        self.entries.retain(|(existing, _)| existing != &phrase);
        if self.entries.len() == before {
            Err(DictionaryError::Missing)
        } else {
            Ok(())
        }
    }

    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }
}

/// Replaces contiguous whole tokens. A mapping never edits the inside of a longer word.
pub fn apply_dictionary(text: &str, dictionary: &Dictionary) -> String {
    apply_terms(text, dictionary)
}

pub(crate) fn apply_terms(text: &str, dictionary: &Dictionary) -> String {
    let mut tokens: Vec<String> = text.split_whitespace().map(str::to_string).collect();
    let mut entries = dictionary.entries.clone();
    entries.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.split_whitespace().count()));
    let mut index = 0;
    while index < tokens.len() {
        let matched = entries.iter().find_map(|(phrase, replacement)| {
            let words: Vec<&str> = phrase.split_whitespace().collect();
            if words.is_empty() || index + words.len() > tokens.len() {
                return None;
            }
            let fits = words
                .iter()
                .enumerate()
                .all(|(offset, word)| token_key(&tokens[index + offset]) == *word);
            fits.then_some((words.len(), replacement.clone()))
        });
        if let Some((width, replacement)) = matched {
            tokens.splice(index..index + width, [replacement]);
        }
        index += 1;
    }
    tokens.join(" ")
}

fn normalize_phrase(phrase: &str) -> Result<String, DictionaryError> {
    let trimmed = acceptable_term(phrase)?;
    let words: Vec<String> = trimmed
        .split_whitespace()
        .map(|word| word.to_ascii_lowercase())
        .collect();
    if words.is_empty() {
        return Err(DictionaryError::Empty);
    }
    Ok(words.join(" "))
}

fn require_text(value: &str) -> Result<String, DictionaryError> {
    acceptable_term(value)
}

fn acceptable_term(value: &str) -> Result<String, DictionaryError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DictionaryError::Empty);
    }
    if trimmed.chars().count() > 120 || trimmed.chars().any(char::is_control) {
        return Err(DictionaryError::Rejected);
    }
    Ok(trimmed.to_string())
}

fn token_key(token: &str) -> String {
    token
        .trim_matches(|character: char| !character.is_ascii_alphanumeric())
        .to_ascii_lowercase()
}
