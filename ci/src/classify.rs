use std::collections::BTreeSet;
use std::fmt;

/// Jobs the aggregate check can select.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lane {
    PathValidation,
    UbuntuPortable,
    UbuntuUi,
    MacosNative,
}

impl Lane {
    pub fn all() -> BTreeSet<Lane> {
        BTreeSet::from([
            Lane::PathValidation,
            Lane::UbuntuPortable,
            Lane::UbuntuUi,
            Lane::MacosNative,
        ])
    }

    pub fn output_name(self) -> &'static str {
        match self {
            Lane::PathValidation => "path_validation",
            Lane::UbuntuPortable => "ubuntu_portable",
            Lane::UbuntuUi => "ubuntu_ui",
            Lane::MacosNative => "macos_native",
        }
    }
}

/// One path from a diff. Renames keep the previous path so both sides are classified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathChange {
    pub path: String,
    pub previous_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffInput {
    pub changes: Vec<PathChange>,
    pub merge_base_present: bool,
    pub trusted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classification {
    pub lanes: BTreeSet<Lane>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassifyError {
    MissingDiff,
    Untrusted,
}

impl fmt::Display for ClassifyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClassifyError::MissingDiff => formatter.write_str("missing diff data"),
            ClassifyError::Untrusted => formatter.write_str("untrusted classification"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Docs,
    Ui,
    Portable,
    Ipc,
    Billing,
    Native,
    Desktop,
    Workflow,
    Unknown,
}

/// Classifies a complete diff. Missing or untrusted inputs fail closed.
pub fn classify(input: &DiffInput) -> Result<Classification, ClassifyError> {
    if !input.merge_base_present {
        return Err(ClassifyError::MissingDiff);
    }
    if !input.trusted {
        return Err(ClassifyError::Untrusted);
    }
    let mut lanes = BTreeSet::new();
    for change in &input.changes {
        lanes.extend(lanes_for_path(&change.path));
        if let Some(previous) = &change.previous_path {
            lanes.extend(lanes_for_path(previous));
        }
    }
    Ok(Classification { lanes })
}

pub fn lanes_for_path(path: &str) -> BTreeSet<Lane> {
    match class_of(path) {
        Class::Docs => BTreeSet::from([Lane::PathValidation]),
        Class::Ui => BTreeSet::from([Lane::UbuntuUi]),
        Class::Portable => BTreeSet::from([Lane::UbuntuPortable]),
        Class::Billing => BTreeSet::from([Lane::UbuntuPortable]),
        Class::Ipc | Class::Desktop => {
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        }
        Class::Native => BTreeSet::from([Lane::UbuntuPortable, Lane::MacosNative]),
        Class::Workflow | Class::Unknown => Lane::all(),
    }
}

pub fn is_allowlisted_doc(path: &str) -> bool {
    let path = normalise(path);
    matches!(
        path.as_str(),
        "README.md"
            | "CHANGELOG.md"
            | "CONTRIBUTING.md"
            | "SECURITY.md"
            | "LICENSE"
            | "LICENSE.md"
            | "COPYING"
    ) || (path.starts_with("docs/") && (path.ends_with(".md") || path.ends_with(".txt")))
}

fn class_of(raw: &str) -> Class {
    let path = normalise(raw);
    if path.is_empty() || path.split('/').any(|part| part == "..") {
        return Class::Unknown;
    }
    if path.starts_with(".github/") || path.starts_with("ci/") {
        return Class::Workflow;
    }
    if is_allowlisted_doc(&path) {
        return Class::Docs;
    }
    if is_ipc(&path) {
        return Class::Ipc;
    }
    if path.starts_with("crates/cost-guard/")
        || path.starts_with("crates/cloud-policy/")
        || path.starts_with("crates/writing-engine/")
    {
        return Class::Billing;
    }
    if is_native(&path) {
        return Class::Native;
    }
    if path == "apps/desktop/package.json" || path == "apps/desktop/package-lock.json" {
        return Class::Desktop;
    }
    if path.starts_with("apps/desktop/") {
        return Class::Ui;
    }
    if path.starts_with("crates/") {
        return Class::Portable;
    }
    Class::Unknown
}

pub(crate) fn is_ipc(path: &str) -> bool {
    path.starts_with("crates/ipc/")
        || path.starts_with("apps/desktop/src/ipc/")
        || path == "apps/desktop/src/client.ts"
        || path == "apps/desktop/src/types.ts"
        || path == "crates/platform-macos/src/ipc.rs"
        || path.starts_with("ipc-fixtures/")
        || path.contains("/ipc-fixtures/")
}

pub(crate) fn is_native(path: &str) -> bool {
    path == "Cargo.toml"
        || path == "Cargo.lock"
        || path == "rust-toolchain.toml"
        || path.starts_with("apps/desktop/src-tauri/")
        || path.starts_with("apps/desktop/capabilities/")
        || path.starts_with("crates/platform-macos/")
        || path.ends_with(".entitlements")
}

pub(crate) fn normalised_path(path: &str) -> String {
    normalise(path)
}

fn normalise(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str) -> PathChange {
        PathChange {
            path: path.to_string(),
            previous_path: None,
        }
    }

    fn classify_paths(paths: &[&str]) -> Classification {
        classify(&DiffInput {
            changes: paths.iter().copied().map(change).collect(),
            merge_base_present: true,
            trusted: true,
        })
        .expect("trusted diff")
    }

    #[test]
    fn docs_only_selects_path_validation() {
        let classification = classify_paths(&["README.md", "docs/guide.md"]);
        assert_eq!(classification.lanes, BTreeSet::from([Lane::PathValidation]));
    }

    #[test]
    fn deleted_portable_path_still_selects_ubuntu() {
        let classification = classify_paths(&["crates/voice-core/src/lib.rs"]);
        assert_eq!(classification.lanes, BTreeSet::from([Lane::UbuntuPortable]));
    }

    #[test]
    fn rename_unions_both_paths() {
        let classification = classify(&DiffInput {
            changes: vec![PathChange {
                path: "apps/desktop/src-tauri/src/lib.rs".to_string(),
                previous_path: Some("crates/voice-core/src/lib.rs".to_string()),
            }],
            merge_base_present: true,
            trusted: true,
        })
        .expect("rename");
        assert_eq!(
            classification.lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::MacosNative])
        );
    }

    #[test]
    fn native_lockfile_selects_macos_and_portable_checks() {
        let classification = classify_paths(&["Cargo.lock"]);
        assert_eq!(
            classification.lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::MacosNative])
        );
    }

    #[test]
    fn mixed_diff_unions_lanes() {
        let classification = classify_paths(&["README.md", "crates/voice-core/src/lib.rs"]);
        assert_eq!(
            classification.lanes,
            BTreeSet::from([Lane::PathValidation, Lane::UbuntuPortable])
        );
    }

    #[test]
    fn unknown_and_classifier_paths_select_every_lane() {
        assert_eq!(classify_paths(&["scripts/tool.sh"]).lanes, Lane::all());
        assert_eq!(
            classify_paths(&[".github/workflows/ci.yml"]).lanes,
            Lane::all()
        );
        assert_eq!(classify_paths(&["ci/src/lib.rs"]).lanes, Lane::all());
    }

    #[test]
    fn ui_ipc_and_billing_paths_follow_the_routing_table() {
        assert_eq!(
            classify_paths(&["apps/desktop/src/App.tsx"]).lanes,
            BTreeSet::from([Lane::UbuntuUi])
        );
        assert_eq!(
            classify_paths(&["crates/ipc/src/lib.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["crates/cost-guard/src/lib.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable])
        );
        assert_eq!(
            classify_paths(&["crates/writing-engine/src/lib.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable])
        );
        assert_eq!(
            classify_paths(&["crates/cloud-policy/src/lib.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable])
        );
    }

    #[test]
    fn platform_contract_and_adapter_ipc_select_macos() {
        assert_eq!(
            classify_paths(&["crates/platform-macos/src/lib.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["crates/platform-macos/src/ipc.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["apps/desktop/src/ipc/parse.ts"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["apps/desktop/src-tauri/src/lib.rs"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["apps/desktop/src/client.ts"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["apps/desktop/src/types.ts"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["rust-toolchain.toml"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::MacosNative])
        );
        assert_eq!(
            classify_paths(&["apps/desktop/package.json"]).lanes,
            BTreeSet::from([Lane::UbuntuPortable, Lane::UbuntuUi, Lane::MacosNative])
        );
    }

    #[test]
    fn missing_diff_and_untrusted_input_fail_closed() {
        let missing = classify(&DiffInput {
            changes: vec![change("README.md")],
            merge_base_present: false,
            trusted: true,
        });
        assert_eq!(missing, Err(ClassifyError::MissingDiff));

        let untrusted = classify(&DiffInput {
            changes: vec![change("README.md")],
            merge_base_present: true,
            trusted: false,
        });
        assert_eq!(untrusted, Err(ClassifyError::Untrusted));
    }

    #[test]
    fn parent_segments_are_unknown() {
        assert_eq!(classify_paths(&["docs/../Cargo.toml"]).lanes, Lane::all());
    }
}
