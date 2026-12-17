use std::fmt;

use crate::classify::PathChange;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffParseError {
    Malformed,
    Unmerged,
}

impl fmt::Display for DiffParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffParseError::Malformed => formatter.write_str("malformed diff"),
            DiffParseError::Unmerged => formatter.write_str("unmerged diff"),
        }
    }
}

/// Parses `git diff --name-status --find-renames -z`.
pub fn parse_diff_z(bytes: &[u8]) -> Result<Vec<PathChange>, DiffParseError> {
    let parts: Vec<&[u8]> = bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .collect();
    let mut changes = Vec::new();
    let mut index = 0;
    while index < parts.len() {
        let status = std::str::from_utf8(parts[index]).map_err(|_| DiffParseError::Malformed)?;
        index += 1;
        if is_rename(status) {
            if index + 1 >= parts.len() {
                return Err(DiffParseError::Malformed);
            }
            let previous = utf8(parts[index])?;
            let path = utf8(parts[index + 1])?;
            index += 2;
            changes.push(PathChange {
                path: path.to_string(),
                previous_path: Some(previous.to_string()),
            });
        } else if is_single_path(status) {
            if index >= parts.len() {
                return Err(DiffParseError::Malformed);
            }
            let path = utf8(parts[index])?;
            index += 1;
            changes.push(PathChange {
                path: path.to_string(),
                previous_path: None,
            });
        } else if is_unmerged(status) {
            return Err(DiffParseError::Unmerged);
        } else {
            return Err(DiffParseError::Malformed);
        }
    }
    Ok(changes)
}

fn utf8(bytes: &[u8]) -> Result<&str, DiffParseError> {
    std::str::from_utf8(bytes).map_err(|_| DiffParseError::Malformed)
}

fn is_single_path(status: &str) -> bool {
    matches!(status, "A" | "M" | "D" | "T")
}

fn is_rename(status: &str) -> bool {
    let Some(score) = status
        .strip_prefix('R')
        .or_else(|| status.strip_prefix('C'))
    else {
        return false;
    };
    !score.is_empty() && score.chars().all(|character| character.is_ascii_digit())
}

fn is_unmerged(status: &str) -> bool {
    status.contains('U') || matches!(status, "AA" | "DD")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deleted_and_renamed_records() {
        let raw = b"D\0crates/voice-core/src/lib.rs\0R100\0README.md\0Cargo.lock\0";
        let changes = parse_diff_z(raw).expect("diff");
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].path, "crates/voice-core/src/lib.rs");
        assert_eq!(changes[0].previous_path, None);
        assert_eq!(changes[1].path, "Cargo.lock");
        assert_eq!(changes[1].previous_path.as_deref(), Some("README.md"));
    }

    #[test]
    fn unmerged_and_truncated_records_fail() {
        assert_eq!(
            parse_diff_z(b"UU\0conflict.rs\0"),
            Err(DiffParseError::Unmerged)
        );
        assert_eq!(
            parse_diff_z(b"R100\0only-old\0"),
            Err(DiffParseError::Malformed)
        );
    }
}
