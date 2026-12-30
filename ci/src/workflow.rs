use crate::RUST_TOOLCHAIN_TOML;

/// Checks the pull-request workflow for pinned actions and a closed permission set.
pub fn check_workflow(workflow: &str) -> Result<(), String> {
    let lowered = workflow.to_ascii_lowercase();
    require(
        workflow.contains("cancel-in-progress: true"),
        "concurrency must cancel obsolete runs",
    )?;
    require(
        workflow.contains("contents: read"),
        "pull requests must be read-only",
    )?;
    require(
        !workflow.contains("contents: write"),
        "write permission is not used",
    )?;
    require(
        workflow.contains("pull_request:"),
        "pull requests must be a trigger",
    )?;
    require(
        workflow.contains("ubuntu-latest"),
        "portable lane must declare Ubuntu",
    )?;
    require(
        workflow.contains("macos-latest"),
        "native lane must declare macOS",
    )?;
    require(
        workflow.contains("if: ${{ !cancelled() }}"),
        "aggregate must ignore a cancelled run",
    )?;
    require(
        workflow.contains("check-workflow"),
        "classify must check the workflow policy",
    )?;
    require(
        workflow.contains("./ci/run-portable-lane.sh"),
        "portable lane must use the scoped runner",
    )?;
    require(
        workflow.contains("portable_scope"),
        "classify must publish the portable scope",
    )?;
    require(
        workflow.contains("check-package"),
        "macOS lane must check package inputs",
    )?;
    require(
        workflow.contains("scan-public"),
        "classify must scan the public tree",
    )?;

    for job in [
        "classify:",
        "path_validation:",
        "ubuntu_portable:",
        "ubuntu_ui:",
        "macos_native:",
        "aggregate:",
    ] {
        require(
            workflow.lines().any(|line| line == format!("  {job}")),
            &format!("missing job {job}"),
        )?;
    }

    for banned in [
        "secrets.",
        "aws",
        "pull_request_target",
        "id-token",
        "whisper",
        "ggml",
        "huggingface",
        "codesign",
        "notar",
        "release",
    ] {
        require(
            !lowered.contains(banned),
            &format!("workflow must not mention {banned}"),
        )?;
    }

    let lines: Vec<&str> = workflow.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("- uses:") else {
            continue;
        };
        let spec = rest.split_whitespace().next().unwrap_or("");
        let Some((action, pin)) = spec.split_once('@') else {
            let label = action_label(spec);
            return Err(format!("line {}: {label} is not pinned", index + 1));
        };
        let pinned = pin.len() == 40 && pin.chars().all(|character| character.is_ascii_hexdigit());
        require(
            pinned,
            &format!("line {}: {action} is not pinned to a commit", index + 1),
        )?;
        if action == "dtolnay/rust-toolchain" {
            require(
                step_toolchain(&lines[index + 1..]) == project_toolchain(),
                &format!(
                    "line {}: the step must install the version in rust-toolchain.toml",
                    index + 1
                ),
            )?;
        }
    }
    Ok(())
}

/// The pinned action does not read `rust-toolchain.toml`, so the step has to repeat the version.
fn step_toolchain<'a>(following: &[&'a str]) -> Option<&'a str> {
    following
        .iter()
        .map(|line| line.trim())
        .take_while(|line| !line.is_empty() && !line.starts_with("- "))
        .find_map(|line| line.strip_prefix("toolchain:"))
        .map(str::trim)
}

fn project_toolchain() -> Option<&'static str> {
    RUST_TOOLCHAIN_TOML
        .lines()
        .find_map(|line| line.strip_prefix("channel = "))
        .map(|value| value.trim_matches('"'))
}

fn action_label(spec: &str) -> &str {
    if spec.is_empty() {
        "action"
    } else {
        spec
    }
}

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WORKFLOW_YML;

    #[test]
    fn repository_workflow_meets_s12() {
        check_workflow(WORKFLOW_YML).unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn floating_actions_and_cloud_permissions_fail() {
        let floating = WORKFLOW_YML.replace(
            "actions/checkout@11d5960a326750d5838078e36cf38b85af677262",
            "actions/checkout@v4",
        );
        assert!(check_workflow(&floating).is_err());

        let privileged = WORKFLOW_YML.replace("contents: read", "contents: write");
        assert!(check_workflow(&privileged).is_err());

        let with_secret = format!("{WORKFLOW_YML}\n# secrets.EXAMPLE\n");
        assert!(check_workflow(&with_secret).is_err());
    }

    #[test]
    fn every_rust_step_installs_the_project_version() {
        assert_eq!(project_toolchain(), Some("1.100.1"));
        let step = "          toolchain: 1.100.1\n";
        assert_eq!(WORKFLOW_YML.matches(step).count(), 4);

        let one_missing = WORKFLOW_YML.replacen(step, "", 1);
        let error = check_workflow(&one_missing).unwrap_err();
        assert!(error.contains("rust-toolchain.toml"), "{error}");

        let another = WORKFLOW_YML.replace(step, "          toolchain: stable\n");
        assert!(check_workflow(&another).is_err());
    }

    #[test]
    fn portable_runner_keeps_native_features_off() {
        let script = include_str!("../run-portable-lane.sh");
        assert!(script.contains("--no-default-features"));
        assert!(script.contains("PORTABLE_SCOPE"));
        let lowered = script.to_ascii_lowercase();
        assert!(!lowered.contains("aws"));
        assert!(!lowered.contains("huggingface"));
    }
}
