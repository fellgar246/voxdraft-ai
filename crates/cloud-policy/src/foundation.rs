use std::fs;
use std::path::Path;

/// Candidate Bedrock inference profile. The label is not verified routing.
pub const CANDIDATE_MODEL: &str = "us.amazon.nova-2-lite-v1:0";
/// Source region named by the candidate profile. Destinations stay unverified.
pub const CANDIDATE_REGION: &str = "us-east-1";

const MAX_FOUNDATION_BYTES: u64 = 4_096;
const PLANNING_INPUT: &str = "0.30";
const PLANNING_OUTPUT: &str = "2.50";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foundation {
    pub profile_name: Option<String>,
    pub profile_expires_ms: Option<u64>,
    pub rate_expires_ms: Option<u64>,
    pub rate_verified: bool,
    pub routing_verified: bool,
    pub content_logging: Option<bool>,
    pub now_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundationDeny {
    MissingProfile,
    ExpiredProfile,
    UnverifiedRates,
    StaleRate,
    UnverifiedRouting,
    LoggingUnknown,
    ContentLogging,
    CredentialField,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundationStatus {
    pub profile: String,
    pub rates: &'static str,
    pub routing: &'static str,
    pub logging: &'static str,
    pub ready: bool,
}

impl Foundation {
    pub fn missing(now_ms: u64) -> Self {
        Self {
            profile_name: None,
            profile_expires_ms: None,
            rate_expires_ms: None,
            rate_verified: false,
            routing_verified: false,
            content_logging: None,
            now_ms,
        }
    }

    pub fn status(&self) -> FoundationStatus {
        let profile = self
            .profile_name
            .clone()
            .filter(|name| valid_profile_name(name))
            .unwrap_or_else(|| "missing".to_string());
        let rates = if !self.rate_verified {
            "unverified"
        } else if self
            .rate_expires_ms
            .is_none_or(|expires| expires <= self.now_ms)
        {
            "expired"
        } else {
            "verified"
        };
        let routing = if self.routing_verified {
            "verified"
        } else {
            "unverified"
        };
        let logging = match self.content_logging {
            None => "unknown",
            Some(false) => "off",
            Some(true) => "on",
        };
        FoundationStatus {
            profile,
            rates,
            routing,
            logging,
            ready: inspect(self).is_ok(),
        }
    }
}

/// Paid dispatch stays refused unless every foundation check is present.
pub fn inspect(foundation: &Foundation) -> Result<(), FoundationDeny> {
    let Some(name) = foundation.profile_name.as_deref() else {
        return Err(FoundationDeny::MissingProfile);
    };
    if !valid_profile_name(name) {
        return Err(FoundationDeny::MissingProfile);
    }
    match foundation.profile_expires_ms {
        Some(expires) if expires > foundation.now_ms => {}
        Some(_) => return Err(FoundationDeny::ExpiredProfile),
        None => return Err(FoundationDeny::ExpiredProfile),
    }
    if !foundation.rate_verified {
        return Err(FoundationDeny::UnverifiedRates);
    }
    match foundation.rate_expires_ms {
        Some(expires) if expires > foundation.now_ms => {}
        Some(_) => return Err(FoundationDeny::StaleRate),
        None => return Err(FoundationDeny::UnverifiedRates),
    }
    if !foundation.routing_verified {
        return Err(FoundationDeny::UnverifiedRouting);
    }
    match foundation.content_logging {
        None => return Err(FoundationDeny::LoggingUnknown),
        Some(true) => return Err(FoundationDeny::ContentLogging),
        Some(false) => {}
    }
    Ok(())
}

/// Read profile section names from an AWS config file. Credential keys are ignored.
pub fn discover_profile_name(
    env_profile: Option<&str>,
    config_text: Option<&str>,
) -> Option<String> {
    if let Some(name) = env_profile.filter(|name| valid_profile_name(name)) {
        return Some(name.to_string());
    }
    let text = config_text?;
    let mut saw_default = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            if credential_key(key.trim()) {
                continue;
            }
        }
        if line == "[default]" {
            saw_default = true;
            continue;
        }
        if let Some(name) = line
            .strip_prefix("[profile ")
            .and_then(|rest| rest.strip_suffix(']'))
        {
            let name = name.trim();
            if valid_profile_name(name) {
                return Some(name.to_string());
            }
        }
    }
    saw_default.then(|| "default".to_string())
}

/// Load a host-side snapshot. A missing file is an incomplete foundation.
/// Credential keys are rejected and never returned.
pub fn load_foundation(path: &Path, env_profile: Option<&str>, now_ms: u64) -> Foundation {
    let mut foundation = Foundation::missing(now_ms);
    if let Some(name) = env_profile.filter(|name| valid_profile_name(name)) {
        foundation.profile_name = Some(name.to_string());
    }
    let Ok(meta) = fs::metadata(path) else {
        return foundation;
    };
    if !meta.is_file() || meta.len() > MAX_FOUNDATION_BYTES {
        return Foundation {
            rate_verified: false,
            routing_verified: false,
            content_logging: None,
            ..foundation
        };
    }
    let Ok(text) = fs::read_to_string(path) else {
        return foundation;
    };
    match parse_foundation(&text, now_ms) {
        Ok(parsed) => parsed,
        Err(_) => Foundation::missing(now_ms),
    }
}

pub fn parse_foundation(text: &str, now_ms: u64) -> Result<Foundation, FoundationDeny> {
    let mut foundation = Foundation::missing(now_ms);
    let mut saw_planning_rate = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(FoundationDeny::Unreadable);
        };
        let key = key.trim();
        let value = value.trim();
        if credential_key(key) {
            return Err(FoundationDeny::CredentialField);
        }
        match key {
            "profile_name" => {
                if !valid_profile_name(value) {
                    return Err(FoundationDeny::MissingProfile);
                }
                foundation.profile_name = Some(value.to_string());
            }
            "profile_expires_ms" => {
                foundation.profile_expires_ms = Some(parse_u64(value)?);
            }
            "rate_expires_ms" => {
                foundation.rate_expires_ms = Some(parse_u64(value)?);
            }
            "rate_verified" => {
                foundation.rate_verified = parse_bool(value)?;
            }
            "routing_verified" => {
                foundation.routing_verified = parse_bool(value)?;
            }
            "content_logging" => {
                foundation.content_logging = match value {
                    "unknown" => None,
                    "off" | "false" => Some(false),
                    "on" | "true" => Some(true),
                    _ => return Err(FoundationDeny::Unreadable),
                };
            }
            "input_usd_per_million" | "output_usd_per_million" => {
                if value == PLANNING_INPUT || value == PLANNING_OUTPUT {
                    saw_planning_rate = true;
                }
            }
            "candidate_model" | "candidate_region" | "price_version" => {}
            _ => return Err(FoundationDeny::Unreadable),
        }
    }
    if saw_planning_rate {
        foundation.rate_verified = false;
    }
    Ok(foundation)
}

fn parse_u64(value: &str) -> Result<u64, FoundationDeny> {
    value.parse().map_err(|_| FoundationDeny::Unreadable)
}

fn parse_bool(value: &str) -> Result<bool, FoundationDeny> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(FoundationDeny::Unreadable),
    }
}

fn valid_profile_name(name: &str) -> bool {
    let len = name.len();
    (1..=64).contains(&len)
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

fn credential_key(key: &str) -> bool {
    matches!(
        key,
        "aws_access_key_id"
            | "aws_secret_access_key"
            | "aws_session_token"
            | "secret"
            | "token"
            | "credential"
            | "credentials"
    )
}

/// Planning figures from the cost model are not a verified rate card.
pub fn planning_rates_are_unverified() -> bool {
    true
}
