use std::collections::BTreeSet;

use crate::classify::{
    classify, is_allowlisted_doc, is_ipc, is_native, normalised_path, ClassifyError, DiffInput,
    Lane,
};

/// Crates the Ubuntu portable lane can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PortablePackage {
    VoiceCore,
    AudioEngine,
    SpeechEngine,
    CloudPolicy,
    WritingEngine,
    PlatformMacos,
    VoxdraftCi,
}

impl PortablePackage {
    pub fn cargo_name(self) -> &'static str {
        match self {
            PortablePackage::VoiceCore => "voice-core",
            PortablePackage::AudioEngine => "audio-engine",
            PortablePackage::SpeechEngine => "speech-engine",
            PortablePackage::CloudPolicy => "cloud-policy",
            PortablePackage::WritingEngine => "writing-engine",
            PortablePackage::PlatformMacos => "platform-macos",
            PortablePackage::VoxdraftCi => "voxdraft-ci",
        }
    }

    fn all() -> BTreeSet<PortablePackage> {
        BTreeSet::from([
            PortablePackage::VoiceCore,
            PortablePackage::AudioEngine,
            PortablePackage::SpeechEngine,
            PortablePackage::CloudPolicy,
            PortablePackage::WritingEngine,
            PortablePackage::PlatformMacos,
            PortablePackage::VoxdraftCi,
        ])
    }
}

/// Portable crates selected for one trusted diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortableScope {
    None,
    All,
    Packages(BTreeSet<PortablePackage>),
}

impl PortableScope {
    pub fn output_value(&self) -> String {
        match self {
            PortableScope::None => "none".to_string(),
            PortableScope::All => "all".to_string(),
            PortableScope::Packages(packages) => packages
                .iter()
                .map(|package| package.cargo_name())
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

/// Selects the portable crate set after lane classification.
///
/// A lockfile, workflow, or unknown path keeps the full portable set.
pub fn portable_scope(input: &DiffInput) -> Result<PortableScope, ClassifyError> {
    let classification = classify(input)?;
    if !classification.lanes.contains(&Lane::UbuntuPortable) {
        return Ok(PortableScope::None);
    }
    let mut all = false;
    let mut packages = BTreeSet::new();
    for change in &input.changes {
        collect_path(&change.path, &mut all, &mut packages);
        if let Some(previous) = &change.previous_path {
            collect_path(previous, &mut all, &mut packages);
        }
    }
    if all || packages.is_empty() {
        Ok(PortableScope::All)
    } else {
        Ok(PortableScope::Packages(packages))
    }
}

fn collect_path(raw: &str, all: &mut bool, packages: &mut BTreeSet<PortablePackage>) {
    if *all {
        return;
    }
    let path = normalised_path(raw);
    if path.is_empty() || path.split('/').any(|part| part == "..") {
        *all = true;
        return;
    }
    if path.starts_with(".github/") || path.starts_with("ci/") {
        *all = true;
        return;
    }
    if is_allowlisted_doc(&path) {
        return;
    }
    if is_ipc(&path) {
        packages.insert(PortablePackage::PlatformMacos);
        return;
    }
    if path == "Cargo.toml" || path == "Cargo.lock" || path == "rust-toolchain.toml" {
        *all = true;
        return;
    }
    if path.starts_with("apps/desktop/src-tauri/")
        || path.starts_with("apps/desktop/capabilities/")
        || path == "apps/desktop/package.json"
        || path == "apps/desktop/package-lock.json"
        || path.ends_with(".entitlements")
    {
        packages.insert(PortablePackage::PlatformMacos);
        return;
    }
    if path.starts_with("apps/desktop/") {
        return;
    }
    if let Some(crate_packages) = packages_for_crate(&path) {
        packages.extend(crate_packages);
        return;
    }
    if is_native(&path) {
        packages.insert(PortablePackage::PlatformMacos);
        return;
    }
    *all = true;
}

fn packages_for_crate(path: &str) -> Option<BTreeSet<PortablePackage>> {
    if path.starts_with("crates/voice-core/") {
        return Some(BTreeSet::from([
            PortablePackage::VoiceCore,
            PortablePackage::PlatformMacos,
        ]));
    }
    if path.starts_with("crates/audio-engine/") {
        return Some(BTreeSet::from([
            PortablePackage::AudioEngine,
            PortablePackage::SpeechEngine,
            PortablePackage::PlatformMacos,
        ]));
    }
    if path.starts_with("crates/speech-engine/") {
        return Some(BTreeSet::from([
            PortablePackage::SpeechEngine,
            PortablePackage::PlatformMacos,
        ]));
    }
    if path.starts_with("crates/cloud-policy/") {
        return Some(BTreeSet::from([
            PortablePackage::CloudPolicy,
            PortablePackage::WritingEngine,
            PortablePackage::PlatformMacos,
        ]));
    }
    if path.starts_with("crates/writing-engine/") {
        return Some(BTreeSet::from([
            PortablePackage::WritingEngine,
            PortablePackage::PlatformMacos,
        ]));
    }
    if path.starts_with("crates/platform-macos/") {
        return Some(BTreeSet::from([PortablePackage::PlatformMacos]));
    }
    if path.starts_with("crates/") {
        return Some(PortablePackage::all());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::PathChange;

    fn change(path: &str) -> PathChange {
        PathChange {
            path: path.to_string(),
            previous_path: None,
        }
    }

    fn scope_paths(paths: &[&str]) -> PortableScope {
        portable_scope(&DiffInput {
            changes: paths.iter().copied().map(change).collect(),
            merge_base_present: true,
            trusted: true,
        })
        .expect("trusted diff")
    }

    #[test]
    fn docs_and_ui_select_no_portable_crates() {
        assert_eq!(scope_paths(&["README.md"]), PortableScope::None);
        assert_eq!(
            scope_paths(&["apps/desktop/src/App.tsx"]),
            PortableScope::None
        );
    }

    #[test]
    fn writing_engine_scopes_dependants() {
        assert_eq!(
            scope_paths(&["crates/writing-engine/src/evaluate.rs"]),
            PortableScope::Packages(BTreeSet::from([
                PortablePackage::WritingEngine,
                PortablePackage::PlatformMacos,
            ]))
        );
    }

    #[test]
    fn cloud_policy_scopes_writing_and_platform() {
        assert_eq!(
            scope_paths(&["crates/cloud-policy/src/ledger.rs"]),
            PortableScope::Packages(BTreeSet::from([
                PortablePackage::CloudPolicy,
                PortablePackage::WritingEngine,
                PortablePackage::PlatformMacos,
            ]))
        );
    }

    #[test]
    fn lockfile_and_unknown_keep_the_full_portable_set() {
        assert_eq!(scope_paths(&["Cargo.lock"]), PortableScope::All);
        assert_eq!(scope_paths(&["scripts/tool.sh"]), PortableScope::All);
        assert_eq!(
            scope_paths(&[".github/workflows/ci.yml"]),
            PortableScope::All
        );
    }

    #[test]
    fn mixed_docs_and_crate_keep_the_crate_scope() {
        assert_eq!(
            scope_paths(&["README.md", "crates/voice-core/src/lib.rs"]),
            PortableScope::Packages(BTreeSet::from([
                PortablePackage::VoiceCore,
                PortablePackage::PlatformMacos,
            ]))
        );
    }

    #[test]
    fn adapter_ipc_scopes_platform_macos() {
        assert_eq!(
            scope_paths(&["crates/platform-macos/src/ipc.rs"]),
            PortableScope::Packages(BTreeSet::from([PortablePackage::PlatformMacos]))
        );
        assert_eq!(
            scope_paths(&["apps/desktop/src/client.ts"]),
            PortableScope::Packages(BTreeSet::from([PortablePackage::PlatformMacos]))
        );
        assert_eq!(scope_paths(&["rust-toolchain.toml"]), PortableScope::All);
    }
}
