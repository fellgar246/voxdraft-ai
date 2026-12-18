use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cloud_policy::{
    attempt_send, local_dictation_available, prepare, Attempt, Consent, Deny, FakeTransport, Ledger,
};

fn temp_ledger() -> (std::path::PathBuf, Ledger) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "voxdraft-policy-{tick}-{serial}-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let ledger = Ledger::open(&path).expect("ledger");
    (path, ledger)
}

fn allowed(consent: &Consent) -> Attempt {
    Attempt {
        endpoint: None,
        credential_supplied: false,
        role_expires_ms: 5_000,
        now_ms: 1_000,
        rate_expires_ms: 9_000,
        routing_verified: true,
        content_logging: false,
        consent_revision: consent.revision(),
        request_id: "req-1".to_string(),
        month: "2026-12".to_string(),
        amount_micro: 10_000,
        price_version: 1,
    }
}

#[test]
fn forged_inputs_and_stale_checks_never_call_transport() {
    let mut consent = Consent::default();
    consent.grant(true, 1, true, false).unwrap();
    let (_path, ledger) = temp_ledger();
    let transport = FakeTransport::new();
    let mut cases = vec![
        (Deny::ForgedEndpoint, {
            let mut attempt = allowed(&consent);
            attempt.endpoint = Some("https://example.invalid".to_string());
            attempt
        }),
        (Deny::CredentialsRejected, {
            let mut attempt = allowed(&consent);
            attempt.credential_supplied = true;
            attempt
        }),
        (Deny::ExpiredRole, {
            let mut attempt = allowed(&consent);
            attempt.role_expires_ms = 500;
            attempt
        }),
        (Deny::UnverifiedRouting, {
            let mut attempt = allowed(&consent);
            attempt.routing_verified = false;
            attempt
        }),
        (Deny::ContentLogging, {
            let mut attempt = allowed(&consent);
            attempt.content_logging = true;
            attempt
        }),
        (Deny::StaleRate, {
            let mut attempt = allowed(&consent);
            attempt.rate_expires_ms = 1_000;
            attempt
        }),
    ];
    for (expected, attempt) in cases.drain(..) {
        let error = prepare(&consent, &attempt).unwrap_err();
        assert_eq!(error, expected);
        assert_eq!(ledger.committed_micro("2026-12").unwrap(), 0);
    }
    assert_eq!(transport.calls, 0);
    assert!(local_dictation_available());
    let logging = Consent::default().grant(true, 1, true, true);
    assert!(logging.is_err());
    let renderer = Consent::default().grant(false, 1, true, false);
    assert!(renderer.is_err());
}

#[test]
fn revocation_before_send_releases_the_hold() {
    let mut consent = Consent::default();
    let revision = consent.grant(true, 1, true, false).unwrap();
    let (_path, ledger) = temp_ledger();
    let transport = FakeTransport::new();
    let mut attempt = allowed(&consent);
    attempt.consent_revision = revision;
    let error = attempt_send(&ledger, &mut consent, &transport, &attempt, |consent| {
        consent.revoke();
    })
    .unwrap_err();
    assert_eq!(error, Deny::ConsentRevoked);
    assert_eq!(transport.calls, 0);
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 0);
    assert!(local_dictation_available());
}
