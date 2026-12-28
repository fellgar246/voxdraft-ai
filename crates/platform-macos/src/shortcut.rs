/// Push-to-talk binding stored by the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutBook {
    binding: Option<String>,
}

impl Default for ShortcutBook {
    fn default() -> Self {
        Self {
            binding: Some(DEFAULT_SHORTCUT.to_string()),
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
    Conflict {
        with: String,
    },
    /// The key cannot be registered, or it would swallow ordinary typing.
    Unsupported,
}

pub fn configure_shortcut(book: &mut ShortcutBook, raw: &str) -> Result<(), ShortcutError> {
    let normalised = normalise(raw);
    if normalised.is_empty() {
        return Err(ShortcutError::Empty);
    }
    if let Some(owner) = conflict_owner(&normalised) {
        return Err(ShortcutError::Conflict { with: owner });
    }
    let (_, modifiers) = key_code(&normalised).ok_or(ShortcutError::Unsupported)?;
    if modifiers & !SHIFT == 0 {
        return Err(ShortcutError::Unsupported);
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

/// Default hold-to-talk binding. The Mac Option key is stored as `alt`.
pub const DEFAULT_SHORTCUT: &str = "alt+space";

const SHIFT: u32 = 0x0200;

pub fn key_code(binding: &str) -> Option<(u32, u32)> {
    let mut modifiers = 0;
    let mut key = "";
    for part in binding.split('+') {
        match part {
            "alt" => modifiers |= 0x0800,
            "meta" => modifiers |= 0x0100,
            "shift" => modifiers |= SHIFT,
            "ctrl" => modifiers |= 0x1000,
            other => key = other,
        }
    }
    let code = match key {
        "space" => 49,
        "a" => 0,
        "d" => 2,
        "s" => 1,
        _ => return None,
    };
    Some((code, modifiers))
}

pub fn event_matches(binding: &str, keycode: u32, flags: u64) -> bool {
    let Some((code, modifiers)) = key_code(binding) else {
        return false;
    };
    if keycode != code {
        return false;
    }
    let alt = flags & 0x0008_0000 != 0;
    let meta = flags & 0x0010_0000 != 0;
    let shift = flags & 0x0002_0000 != 0;
    let ctrl = flags & 0x0004_0000 != 0;
    alt == (modifiers & 0x0800 != 0)
        && meta == (modifiers & 0x0100 != 0)
        && shift == (modifiers & SHIFT != 0)
        && ctrl == (modifiers & 0x1000 != 0)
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

    #[test]
    fn a_key_that_cannot_register_or_blocks_typing_is_refused() {
        let mut book = ShortcutBook::default();
        for binding in ["ctrl+shift+f", "s", "space", "shift+a"] {
            assert_eq!(
                configure_shortcut(&mut book, binding),
                Err(ShortcutError::Unsupported),
                "{binding}"
            );
        }
        assert_eq!(book.binding(), DEFAULT_SHORTCUT);
    }

    #[test]
    fn option_space_matches_only_that_chord() {
        assert!(event_matches("alt+space", 49, 0x0008_0000));
        assert!(!event_matches("alt+space", 49, 0));
        assert!(!event_matches("ctrl+shift+space", 49, 0x0008_0000));
        assert!(event_matches(
            "ctrl+shift+space",
            49,
            0x0004_0000 | 0x0002_0000
        ));
    }
}
