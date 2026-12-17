/// Push-to-talk binding stored by the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutBook {
    binding: Option<String>,
}

impl Default for ShortcutBook {
    fn default() -> Self {
        Self {
            binding: Some("alt+space".to_string()),
        }
    }
}

impl ShortcutBook {
    pub fn binding(&self) -> &str {
        self.binding.as_deref().unwrap_or("")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutError {
    Empty,
    Conflict { with: String },
}

pub fn configure_shortcut(book: &mut ShortcutBook, raw: &str) -> Result<(), ShortcutError> {
    let normalised = normalise(raw);
    if normalised.is_empty() {
        return Err(ShortcutError::Empty);
    }
    if let Some(owner) = conflict_owner(&normalised) {
        return Err(ShortcutError::Conflict { with: owner });
    }
    book.binding = Some(normalised);
    Ok(())
}

fn normalise(raw: &str) -> String {
    let mut modifiers = Vec::new();
    let mut key = String::new();
    for part in raw
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let token = canonical(part);
        match token.as_str() {
            "alt" | "meta" | "ctrl" | "shift" => modifiers.push(token),
            _ => key = token,
        }
    }
    if key.is_empty() {
        return String::new();
    }
    modifiers.sort();
    modifiers.dedup();
    if modifiers.is_empty() {
        key
    } else {
        format!("{}+{key}", modifiers.join("+"))
    }
}

fn canonical(part: &str) -> String {
    match part.to_ascii_lowercase().as_str() {
        "option" | "opt" | "alt" => "alt".to_string(),
        "command" | "cmd" | "meta" => "meta".to_string(),
        "control" | "ctrl" => "ctrl".to_string(),
        "shift" => "shift".to_string(),
        other => other.to_string(),
    }
}

fn conflict_owner(binding: &str) -> Option<String> {
    let key = binding.rsplit('+').next().unwrap_or(binding);
    if key == "escape" {
        return Some("Cancel".to_string());
    }
    match binding {
        "meta+space" => Some("Spotlight".to_string()),
        "meta+tab" => Some("App switcher".to_string()),
        "meta+q" => Some("Quit".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicting_shortcuts_are_rejected_and_the_saved_binding_stays() {
        let mut book = ShortcutBook::default();
        assert_eq!(book.binding(), "alt+space");
        let error = configure_shortcut(&mut book, "Command+Space").unwrap_err();
        assert_eq!(
            error,
            ShortcutError::Conflict {
                with: "Spotlight".to_string()
            }
        );
        assert_eq!(book.binding(), "alt+space");

        let cancel = configure_shortcut(&mut book, "Escape").unwrap_err();
        assert_eq!(
            cancel,
            ShortcutError::Conflict {
                with: "Cancel".to_string()
            }
        );
        assert_eq!(book.binding(), "alt+space");
        assert!(configure_shortcut(&mut book, "  ").is_err());
        assert!(configure_shortcut(&mut book, "ctrl+shift+d").is_ok());
        assert_eq!(book.binding(), "ctrl+shift+d");
    }
}
