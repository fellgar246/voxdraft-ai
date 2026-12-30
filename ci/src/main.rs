use std::env;
use std::fs::OpenOptions;
use std::io::Write;
use std::process::{Command, ExitCode};

use voxdraft_ci::{
    check_distribution, check_package_inputs, check_workflow, classify, is_allowlisted_doc,
    parse_diff_z, portable_scope, scan_public, signature_kind_from_codesign, DiffInput,
    DistributionEvidence, Lane, PortableScope, WORKFLOW_YML,
};

const TAURI_CONF: &str = include_str!("../../apps/desktop/src-tauri/tauri.conf.json");
const INFO_PLIST: &str = include_str!("../../apps/desktop/src-tauri/Info.plist");
const ENTITLEMENTS: &str = include_str!("../../apps/desktop/src-tauri/Entitlements.plist");
const CAPABILITIES: &str = include_str!("../../apps/desktop/src-tauri/capabilities/default.json");

fn main() -> ExitCode {
    match env::args().nth(1).as_deref() {
        Some("classify") => classify_command(),
        Some("check-workflow") => match check_workflow(WORKFLOW_YML) {
            Ok(()) => {
                println!("workflow policy ok");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::from(1)
            }
        },
        Some("check-package") => {
            match check_package_inputs(TAURI_CONF, INFO_PLIST, ENTITLEMENTS, CAPABILITIES) {
                Ok(()) => {
                    println!("package inputs ok");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::from(1)
                }
            }
        }
        Some("scan-public") => scan_public_command(),
        Some("check-distribution") => check_distribution_command(),
        _ => {
            eprintln!(
                "usage: voxdraft-ci classify | check-workflow | check-package | scan-public | check-distribution"
            );
            ExitCode::from(2)
        }
    }
}

fn check_distribution_command() -> ExitCode {
    let bundle = env::args().nth(2).unwrap_or_default();
    if bundle.is_empty() {
        eprintln!("usage: voxdraft-ci check-distribution path/to/VoxDraft.app");
        return ExitCode::from(2);
    }
    let identity_list = command_stdout("security", &["find-identity", "-v", "-p", "codesigning"])
        .unwrap_or_default();
    let codesign_info =
        command_stderr_or_stdout("codesign", &["-dv", "--verbose=2", &bundle]).unwrap_or_default();
    let verify_ok = Command::new("codesign")
        .args(["--verify", "--deep", "--strict", &bundle])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    let evidence = DistributionEvidence {
        developer_id_present: identity_list.contains("Developer ID Application"),
        signature_kind: signature_kind_from_codesign(&codesign_info).to_string(),
        verify_ok,
    };
    match check_distribution(&evidence) {
        Ok(()) => {
            println!("signed distribution artefact verified");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn command_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        None
    }
}

fn command_stderr_or_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    Some(text)
}

fn scan_public_command() -> ExitCode {
    let Some(root) = git_stdout(&["rev-parse", "--show-toplevel"]) else {
        eprintln!("unreadable repository root");
        return ExitCode::from(1);
    };
    let root = String::from_utf8_lossy(&root).trim().to_string();
    if std::env::set_current_dir(&root).is_err() {
        eprintln!("unreadable repository root");
        return ExitCode::from(1);
    }
    let Some(listed) = git_stdout(&["ls-files", "-z"]) else {
        eprintln!("unreadable tracked paths");
        return ExitCode::from(1);
    };
    let paths: Vec<String> = listed
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();
    let mut files = Vec::new();
    for path in &paths {
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("unreadable tracked file");
            return ExitCode::from(1);
        };
        if bytes.contains(&0) {
            continue;
        }
        files.push((path.clone(), String::from_utf8_lossy(&bytes).into_owned()));
    }
    match scan_public(&paths, &files) {
        Ok(()) => {
            println!("public scan ok");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn classify_command() -> ExitCode {
    let base = env::var("BASE_SHA").unwrap_or_default();
    let head = env::var("HEAD_SHA").unwrap_or_default();
    if invalid_bound(&base) || invalid_bound(&head) {
        eprintln!("missing diff bounds");
        return ExitCode::from(1);
    }
    let Some(merge_base) = git_stdout(&["merge-base", &base, &head]) else {
        eprintln!("missing merge base");
        return ExitCode::from(1);
    };
    let merge_base = String::from_utf8_lossy(&merge_base).trim().to_string();
    if invalid_bound(&merge_base) {
        eprintln!("missing merge base");
        return ExitCode::from(1);
    }
    let Some(diff) = git_stdout(&[
        "diff",
        "--name-status",
        "--find-renames",
        "-z",
        &merge_base,
        &head,
    ]) else {
        eprintln!("unreadable diff");
        return ExitCode::from(1);
    };
    let changes = match parse_diff_z(&diff) {
        Ok(changes) => changes,
        Err(error) => {
            eprintln!("untrusted diff: {error}");
            return ExitCode::from(1);
        }
    };
    let classification = match classify(&DiffInput {
        changes: changes.clone(),
        merge_base_present: true,
        trusted: true,
    }) {
        Ok(classification) => classification,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    if docs_only_requested() && !docs_only(&classification.lanes, &changes) {
        eprintln!("docs lane expected only allowlisted documentation paths");
        return ExitCode::from(1);
    }
    let scope = match portable_scope(&DiffInput {
        changes,
        merge_base_present: true,
        trusted: true,
    }) {
        Ok(scope) => scope,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = write_outputs(&classification.lanes, &scope) {
        eprintln!("{error}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn docs_only_requested() -> bool {
    matches!(
        env::var("VOXDRAFT_DOCS_ONLY").ok().as_deref(),
        Some("true" | "True" | "TRUE")
    )
}

fn docs_only(
    lanes: &std::collections::BTreeSet<Lane>,
    changes: &[voxdraft_ci::PathChange],
) -> bool {
    lanes.iter().all(|lane| *lane == Lane::PathValidation)
        && changes.iter().all(|change| {
            is_allowlisted_doc(&change.path)
                && change
                    .previous_path
                    .as_deref()
                    .is_none_or(is_allowlisted_doc)
        })
}

fn invalid_bound(value: &str) -> bool {
    let value = value.trim();
    value.is_empty() || value.chars().all(|character| character == '0')
}

fn git_stdout(args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git").args(args).output().ok()?;
    if output.status.success() {
        Some(output.stdout)
    } else {
        None
    }
}

fn write_outputs(
    selected: &std::collections::BTreeSet<Lane>,
    scope: &PortableScope,
) -> Result<(), String> {
    let mut body = String::new();
    for lane in [
        Lane::PathValidation,
        Lane::UbuntuPortable,
        Lane::UbuntuUi,
        Lane::MacosNative,
    ] {
        let value = if selected.contains(&lane) {
            "true"
        } else {
            "false"
        };
        let line = format!("{}={value}\n", lane.output_name());
        print!("{line}");
        body.push_str(&line);
    }
    let scope_line = format!("portable_scope={}\n", scope.output_value());
    print!("{scope_line}");
    body.push_str(&scope_line);
    if let Ok(path) = env::var("GITHUB_OUTPUT") {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|error| error.to_string())?;
        file.write_all(body.as_bytes())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
