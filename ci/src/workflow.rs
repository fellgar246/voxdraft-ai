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

    for (index, line) in workflow.lines().enumerate() {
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
    }
    Ok(())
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
}
