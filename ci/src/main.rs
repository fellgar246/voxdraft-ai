use std::env;
use std::fs::OpenOptions;
use std::io::Write;
use std::process::{Command, ExitCode};

use voxdraft_ci::{
    check_package_inputs, check_workflow, classify, is_allowlisted_doc, parse_diff_z,
    portable_scope, DiffInput, Lane, PortableScope, WORKFLOW_YML,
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
        _ => {
            eprintln!("usage: voxdraft-ci classify | check-workflow | check-package");
            ExitCode::from(2)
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
