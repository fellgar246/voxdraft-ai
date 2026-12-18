#[cfg(test)]
mod tests {
    fn dependency_entries(manifest: &str) -> Vec<&str> {
        let Some(after) = manifest.split("[dependencies]").nth(1) else {
            return vec!["missing [dependencies] section"];
        };
        let body = after.split('[').next().unwrap_or("");
        body.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    }

    #[test]
    fn foundation_crates_have_no_third_party_dependencies() {
        for manifest in [
            include_str!("../../crates/voice-core/Cargo.toml"),
            include_str!("../Cargo.toml"),
        ] {
            let entries = dependency_entries(manifest);
            assert!(entries.is_empty(), "{entries:?}");
            let lowered = manifest.to_ascii_lowercase();
            assert!(!lowered.contains("tauri"));
            assert!(!lowered.contains("aws"));
        }
    }

    #[test]
    fn workspace_members_are_the_foundation_crates() {
        let manifest = include_str!("../../Cargo.toml");
        assert!(manifest.contains("crates/voice-core"));
        assert!(manifest.contains("crates/audio-engine"));
        assert!(manifest.contains("crates/speech-engine"));
        assert!(manifest.contains("crates/cloud-policy"));
        assert!(manifest.contains("crates/writing-engine"));
        assert!(manifest.contains("crates/platform-macos"));
        assert!(manifest.contains("apps/desktop/src-tauri"));
        assert!(manifest.contains("\"ci\""));
        assert!(!manifest.to_ascii_lowercase().contains("aws"));
    }
}
