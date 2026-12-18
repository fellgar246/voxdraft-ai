use voice_core::TargetKind;

/// Facts collected from the focused control. Field text is never included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldFacts {
    pub accessibility_trusted: bool,
    pub bundle_id: Option<String>,
    pub role: Option<String>,
    pub subrole: Option<String>,
    pub selected_len: Option<u64>,
    pub editable: Option<bool>,
}

const TERMINALS: &[&str] = &[
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "net.kovidgoyal.kitty",
    "io.alacritty",
    "com.github.wez.wezterm",
];

const EXCLUDED: &[&str] = &["com.apple.keychainaccess"];

const TEXT_ROLES: &[&str] = &["AXTextField", "AXTextArea", "AXComboBox"];

/// Classify a destination without reading its contents.
pub fn classify_target(facts: &FieldFacts) -> TargetKind {
    if let Some(bundle) = facts.bundle_id.as_deref() {
        if EXCLUDED.contains(&bundle) {
            return TargetKind::Excluded;
        }
    }
    if !facts.accessibility_trusted {
        return TargetKind::Unknown;
    }
    if is_secure(facts) {
        return TargetKind::Secure;
    }
    if let Some(bundle) = facts.bundle_id.as_deref() {
        if TERMINALS.contains(&bundle) {
            return TargetKind::Terminal;
        }
        if bundle == "com.voxdraft.desktop" {
            return TargetKind::Unknown;
        }
    }
    if facts.selected_len.unwrap_or(0) > 0 {
        return TargetKind::Selection;
    }
    let text_role = facts
        .role
        .as_deref()
        .is_some_and(|role| TEXT_ROLES.contains(&role));
    if text_role && facts.editable != Some(false) {
        return TargetKind::Eligible;
    }
    TargetKind::Unknown
}

fn is_secure(facts: &FieldFacts) -> bool {
    matches!(facts.role.as_deref(), Some("AXSecureTextField"))
        || matches!(facts.subrole.as_deref(), Some("AXSecureTextField"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trusted(role: &str) -> FieldFacts {
        FieldFacts {
            accessibility_trusted: true,
            bundle_id: Some("com.apple.TextEdit".to_string()),
            role: Some(role.to_string()),
            editable: Some(true),
            ..FieldFacts::default()
        }
    }

    #[test]
    fn classifies_secure_terminal_selection_and_missing_trust() {
        let mut secure = trusted("AXSecureTextField");
        assert_eq!(classify_target(&secure), TargetKind::Secure);
        secure.role = Some("AXTextField".to_string());
        secure.subrole = Some("AXSecureTextField".to_string());
        assert_eq!(classify_target(&secure), TargetKind::Secure);

        let mut terminal = trusted("AXTextArea");
        terminal.bundle_id = Some("com.apple.Terminal".to_string());
        assert_eq!(classify_target(&terminal), TargetKind::Terminal);

        let mut selected = trusted("AXTextArea");
        selected.selected_len = Some(4);
        assert_eq!(classify_target(&selected), TargetKind::Selection);

        let mut excluded = trusted("AXTextField");
        excluded.bundle_id = Some("com.apple.keychainaccess".to_string());
        assert_eq!(classify_target(&excluded), TargetKind::Excluded);

        assert_eq!(
            classify_target(&trusted("AXTextArea")),
            TargetKind::Eligible
        );

        let mut untrusted = trusted("AXTextField");
        untrusted.accessibility_trusted = false;
        assert_eq!(classify_target(&untrusted), TargetKind::Unknown);

        let mut own = trusted("AXTextField");
        own.bundle_id = Some("com.voxdraft.desktop".to_string());
        assert_eq!(classify_target(&own), TargetKind::Unknown);
    }
}
