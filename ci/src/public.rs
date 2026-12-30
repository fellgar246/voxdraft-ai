/// Scans tracked public-repository paths and text. Secret values are never printed.
pub fn scan_public(paths: &[String], files: &[(String, String)]) -> Result<(), String> {
    for path in paths {
        if forbidden_public_path(path) {
            return Err(format!("tracked path is not public: {path}"));
        }
    }
    for (path, text) in files {
        if let Some(reason) = forbidden_public_text(text) {
            return Err(format!("{path}: {reason}"));
        }
    }
    Ok(())
}

pub fn forbidden_public_path(path: &str) -> bool {
    let lowered = path.replace('\\', "/").to_ascii_lowercase();
    lowered.contains(&workspace_dir())
        || lowered.contains("master_plan")
        || lowered.contains("implementation_status")
        || lowered.starts_with("specs/")
        || lowered.starts_with("reports/")
        || lowered.starts_with("validation/")
        || lowered.ends_with(".env")
        || lowered.ends_with("/.env")
        || lowered.ends_with("/credentials")
        || lowered.ends_with(".pem")
        || lowered.ends_with(".ggml")
        || (lowered.contains("ggml") && lowered.ends_with(".bin"))
        || lowered.ends_with("cloud-foundation.txt")
}

fn forbidden_public_text(text: &str) -> Option<&'static str> {
    if text.contains(&home_prefix()) {
        return Some("tracked text contains a local home path");
    }
    if text.contains(&workspace_name())
        || text.contains(&master_plan_name())
        || text.contains(&status_name())
    {
        return Some("tracked text names a construction document");
    }
    if private_key_markers()
        .iter()
        .any(|marker| text.contains(marker))
    {
        return Some("tracked text contains a private key");
    }
    if live_aws_access_key(text) {
        return Some("tracked text contains an AWS access key");
    }
    if live_aws_secret(text) {
        return Some("tracked text contains an AWS secret");
    }
    None
}

fn live_aws_access_key(text: &str) -> bool {
    let example = example_access_key();
    let prefix = access_key_prefix();
    let bytes = text.as_bytes();
    bytes.windows(20).any(|window| {
        window.starts_with(prefix.as_bytes())
            && window[4..]
                .iter()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            && window != example.as_bytes()
    })
}

fn live_aws_secret(text: &str) -> bool {
    let example = example_secret_key();
    for line in text.lines() {
        let Some((_, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        if value == example {
            continue;
        }
        if value.len() == 40
            && value.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '/' || character == '+'
            })
        {
            return true;
        }
    }
    false
}

fn home_prefix() -> String {
    format!("/{}{}", "Users", "/")
}

fn workspace_dir() -> String {
    format!("{}-{}", "voxdraft", "workspace")
}

fn workspace_name() -> String {
    format!("{}-{}", "VoxDraft", "Workspace")
}

fn master_plan_name() -> String {
    format!("{}.md", "MASTER_PLAN")
}

fn status_name() -> String {
    format!("{}.md", "IMPLEMENTATION_STATUS")
}

fn private_key_markers() -> [String; 4] {
    [
        format!("{} {}", "BEGIN", "PRIVATE KEY"),
        format!("{} {} {}", "BEGIN", "RSA", "PRIVATE KEY"),
        format!("{} {} {}", "BEGIN", "OPENSSH", "PRIVATE KEY"),
        format!("{} {} {}", "BEGIN", "EC", "PRIVATE KEY"),
    ]
}

fn access_key_prefix() -> String {
    format!("{}{}", "AK", "IA")
}

fn example_access_key() -> String {
    format!("{}{}", access_key_prefix(), "IOSFODNN7EXAMPLE")
}

fn example_secret_key() -> String {
    format!("{}{}", "wJalrXUtnFEMI/K7MDENG/", "bPxRfiCYEXAMPLEKEY")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_public_markers_allow_the_documentation_example() {
        let files = vec![(
            "crates/cloud-policy/tests/t13_foundation.rs".to_string(),
            format!(
                "aws_secret_access_key={}\n{}",
                example_secret_key(),
                example_access_key()
            ),
        )];
        scan_public(
            &["crates/cloud-policy/tests/t13_foundation.rs".to_string()],
            &files,
        )
        .unwrap();
    }

    #[test]
    fn construction_weights_and_credentials_are_forbidden_paths() {
        assert!(forbidden_public_path(&format!(
            "{}/{}",
            workspace_name(),
            master_plan_name()
        )));
        assert!(forbidden_public_path("reports/B27.md"));
        assert!(forbidden_public_path("models/ggml-base.bin"));
        assert!(forbidden_public_path(".aws/credentials"));
        assert!(forbidden_public_path("cloud-foundation.txt"));
        assert!(!forbidden_public_path("README.md"));
        assert!(!forbidden_public_path("crates/speech-engine/src/pins.rs"));
        assert!(scan_public(&["reports/B27.md".to_string()], &[]).is_err());
    }

    #[test]
    fn live_keys_and_home_paths_fail_without_echoing_the_value() {
        let live_key = format!("{}{}", access_key_prefix(), "ZZZZZZZZZZZZZZZZ");
        let error = scan_public(
            &["notes.txt".to_string()],
            &[("notes.txt".to_string(), live_key.clone())],
        )
        .unwrap_err();
        assert!(error.contains("AWS access key"));
        assert!(!error.contains(&live_key));

        let home = format!("{}example/secret", home_prefix());
        let home_error = scan_public(
            &["notes.txt".to_string()],
            &[("notes.txt".to_string(), home.clone())],
        )
        .unwrap_err();
        assert!(home_error.contains("local home path"));
        assert!(!home_error.contains(&home));
    }

    #[test]
    fn scanner_source_does_not_fail_its_own_scan() {
        let source = include_str!("public.rs");
        scan_public(
            &["ci/src/public.rs".to_string()],
            &[("ci/src/public.rs".to_string(), source.to_string())],
        )
        .unwrap();
    }
}
