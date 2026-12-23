use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use cloud_policy::{
    discover_profile_name, inspect, live_dispatch_allowed, load_foundation,
    local_dictation_available, parse_foundation, planning_rates_are_unverified, FakeTransport,
    Foundation, FoundationDeny, CANDIDATE_MODEL,
};

fn ready() -> Foundation {
    Foundation {
        profile_name: Some("voxdraft-dev".to_string()),
        profile_expires_ms: Some(9_000),
        rate_expires_ms: Some(9_000),
        rate_verified: true,
        routing_verified: true,
        content_logging: Some(false),
        now_ms: 1_000,
    }
}

fn temp_file(name: &str, body: &str) -> std::path::PathBuf {
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "voxdraft-foundation-{name}-{tick}-{}.txt",
        std::process::id()
    ));
    fs::write(&path, body).expect("foundation file");
    path
}

#[test]
fn missing_or_stale_foundation_checks_refuse() {
    let transport = FakeTransport::new();
    let mut missing = ready();
    missing.profile_name = None;
    assert_eq!(inspect(&missing), Err(FoundationDeny::MissingProfile));

    let mut expired = ready();
    expired.profile_expires_ms = Some(500);
    assert_eq!(inspect(&expired), Err(FoundationDeny::ExpiredProfile));

    let mut rates = ready();
    rates.rate_verified = false;
    assert_eq!(inspect(&rates), Err(FoundationDeny::UnverifiedRates));

    let mut stale = ready();
    stale.rate_expires_ms = Some(1_000);
    assert_eq!(inspect(&stale), Err(FoundationDeny::StaleRate));

    let mut routing = ready();
    routing.routing_verified = false;
    assert_eq!(inspect(&routing), Err(FoundationDeny::UnverifiedRouting));

    let mut unknown = ready();
    unknown.content_logging = None;
    assert_eq!(inspect(&unknown), Err(FoundationDeny::LoggingUnknown));

    let mut logging = ready();
    logging.content_logging = Some(true);
    assert_eq!(inspect(&logging), Err(FoundationDeny::ContentLogging));

    assert!(inspect(&ready()).is_ok());
    assert_eq!(transport.calls, 0);
    assert!(local_dictation_available());
    assert_eq!(CANDIDATE_MODEL, "us.amazon.nova-2-lite-v1:0");
}

#[test]
fn planning_rates_do_not_count_as_verified() {
    assert!(planning_rates_are_unverified());
    let parsed = parse_foundation(
        "\
profile_name=voxdraft-dev
profile_expires_ms=9000
rate_expires_ms=9000
rate_verified=true
routing_verified=true
content_logging=off
input_usd_per_million=0.30
output_usd_per_million=2.50
",
        1_000,
    )
    .expect("parse");
    assert!(!parsed.rate_verified);
    assert_eq!(inspect(&parsed), Err(FoundationDeny::UnverifiedRates));
    assert_eq!(parsed.status().rates, "unverified");
}

#[test]
fn credential_fields_are_rejected_without_echoing_the_value() {
    let secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    let error = parse_foundation(
        &format!("profile_name=voxdraft-dev\naws_secret_access_key={secret}\n"),
        1_000,
    )
    .unwrap_err();
    assert_eq!(error, FoundationDeny::CredentialField);

    let path = temp_file(
        "secret",
        &format!("profile_name=voxdraft-dev\naws_secret_access_key={secret}\n"),
    );
    let loaded = load_foundation(&path, None, 1_000);
    let status = loaded.status();
    let rendered = format!("{status:?}{loaded:?}");
    assert!(!rendered.contains(secret));
    assert!(!rendered.contains("aws_secret_access_key"));
    assert_eq!(inspect(&loaded), Err(FoundationDeny::MissingProfile));
    let _ = fs::remove_file(path);
}

#[test]
fn a_missing_file_keeps_the_foundation_incomplete() {
    let path = std::env::temp_dir().join("voxdraft-foundation-absent.txt");
    let _ = fs::remove_file(&path);
    let loaded = load_foundation(&path, Some("voxdraft-dev"), 1_000);
    assert_eq!(loaded.profile_name.as_deref(), Some("voxdraft-dev"));
    assert_eq!(inspect(&loaded), Err(FoundationDeny::ExpiredProfile));
    assert!(!loaded.status().ready);
}

#[test]
fn config_headers_can_name_a_profile_without_reading_secrets() {
    let secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    let config = format!(
        "[default]\naws_secret_access_key={secret}\nregion=us-east-1\n[profile voxdraft-dev]\nregion=us-east-1\n"
    );
    assert_eq!(
        discover_profile_name(None, Some(&config)).as_deref(),
        Some("voxdraft-dev")
    );
    assert_eq!(
        discover_profile_name(Some("from-env"), Some(&config)).as_deref(),
        Some("from-env")
    );
    assert_eq!(
        discover_profile_name(None, Some("[default]\nregion=us-east-1\n")).as_deref(),
        Some("default")
    );
    let rendered = format!("{:?}", discover_profile_name(None, Some(&config)));
    assert!(!rendered.contains(secret));
    assert!(!live_dispatch_allowed(&ready()));
}
