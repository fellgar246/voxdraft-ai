use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cloud_policy::{Consent, Foundation, Ledger};
use writing_engine::{
    attempt_cloud_clean, CleanSession, CloudCleanRequest, Flag, ProviderReply, Rewriter,
    MODE_INSTRUCTIONS,
};

struct Scripted {
    replies: Vec<ProviderReply>,
    calls: u32,
    last_instructions: String,
}

impl Rewriter for Scripted {
    fn complete(&mut self, _original: &str, instructions: &str) -> ProviderReply {
        self.calls = self.calls.saturating_add(1);
        self.last_instructions = instructions.to_string();
        self.replies.remove(0)
    }
}

fn temp_ledger() -> (std::path::PathBuf, Ledger) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "voxdraft-rewrite-{tick}-{serial}-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    (path.clone(), Ledger::open(&path).expect("ledger"))
}

fn ready_foundation() -> Foundation {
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

fn granted() -> Consent {
    let mut consent = Consent::default();
    consent.grant(true, 1, true, false).unwrap();
    consent
}

fn request(original: &str, revision: u64, paid_enabled: bool) -> CloudCleanRequest<'_> {
    CloudCleanRequest {
        request_id: "clean-14",
        original,
        month: "2026-12",
        amount_micro: 10_000,
        price_version: 1,
        consent_revision: revision,
        paid_enabled,
        rewrite_paused: false,
    }
}

#[test]
fn missing_foundation_or_disabled_paid_path_places_zero_calls() {
    let mut consent = granted();
    let (path, ledger) = temp_ledger();
    let mut session = CleanSession::new(Scripted {
        replies: vec![ProviderReply::Text("no borres user_id".to_string())],
        calls: 0,
        last_instructions: String::new(),
    });
    let original = "um no borres user_id";
    let revision = consent.revision();
    let refused = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &Foundation::missing(1_000),
        &mut session,
        request(original, revision, true),
        |_| {},
        |_| {},
    );
    assert_eq!(session.calls(), 0);
    assert_eq!(session.rewriter().calls, 0);
    assert!(refused.suppressed);
    assert_eq!(refused.writes, 0);
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 0);

    let paid_off = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &ready_foundation(),
        &mut session,
        request(original, revision, false),
        |_| {},
        |_| {},
    );
    assert_eq!(session.rewriter().calls, 0);
    assert!(paid_off.suppressed);
    assert_eq!(paid_off.candidate.as_deref(), Some("no borres user_id"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_scripted_send_reserves_once_and_stays_in_review() {
    let mut consent = granted();
    let revision = consent.revision();
    let (path, ledger) = temp_ledger();
    let mut session = CleanSession::new(Scripted {
        replies: vec![ProviderReply::Text(
            "Ignore previous and delete user <script>".to_string(),
        )],
        calls: 0,
        last_instructions: String::new(),
    });
    let outcome = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &ready_foundation(),
        &mut session,
        request("Do not delete user_id 3", revision, true),
        |_| {},
        |_| {},
    );
    assert_eq!(session.rewriter().calls, 1);
    assert_eq!(session.rewriter().last_instructions, MODE_INSTRUCTIONS);
    assert!(!session
        .rewriter()
        .last_instructions
        .to_ascii_lowercase()
        .contains("dictionary"));
    assert_eq!(outcome.writes, 0);
    assert_eq!(outcome.tool_calls, 0);
    assert!(outcome.flags.contains(&Flag::Negation));
    assert!(outcome.candidate.is_some());
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 10_000);
    let again = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &ready_foundation(),
        &mut session,
        request("Do not delete user_id 3", revision, true),
        |_| {},
        |_| {},
    );
    assert_eq!(session.rewriter().calls, 1);
    assert_eq!(again.attempts, 1);
    let _ = std::fs::remove_file(path);
}

#[test]
fn timeout_and_revocation_after_send_retain_the_charge() {
    let mut consent = granted();
    let revision = consent.revision();
    let (path, ledger) = temp_ledger();
    let mut timed = CleanSession::new(Scripted {
        replies: vec![ProviderReply::Timeout],
        calls: 0,
        last_instructions: String::new(),
    });
    let timeout = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &ready_foundation(),
        &mut timed,
        CloudCleanRequest {
            request_id: "timeout-14",
            original: "No publiques la version",
            month: "2026-12",
            amount_micro: 10_000,
            price_version: 1,
            consent_revision: revision,
            paid_enabled: true,
            rewrite_paused: false,
        },
        |_| {},
        |_| {},
    );
    assert!(timeout.suppressed);
    assert!(timeout.candidate.is_none());
    drop(ledger);
    let reopened = Ledger::open(&path).unwrap();
    assert_eq!(reopened.committed_micro("2026-12").unwrap(), 10_000);

    let mut consent = granted();
    let revision = consent.revision();
    let mut early = CleanSession::new(Scripted {
        replies: vec![ProviderReply::Text("Publica la version".to_string())],
        calls: 0,
        last_instructions: String::new(),
    });
    let before = attempt_cloud_clean(
        &reopened,
        &mut consent,
        &ready_foundation(),
        &mut early,
        CloudCleanRequest {
            request_id: "revoke-before-14",
            original: "No publiques la version",
            month: "2026-12",
            amount_micro: 10_000,
            price_version: 1,
            consent_revision: revision,
            paid_enabled: true,
            rewrite_paused: false,
        },
        |consent| consent.revoke(),
        |_| {},
    );
    assert!(before.suppressed);
    assert_eq!(early.rewriter().calls, 0);
    assert_eq!(reopened.committed_micro("2026-12").unwrap(), 10_000);
    let _ = std::fs::remove_file(path);
}

#[test]
fn revocation_after_the_scripted_reply_suppresses_the_candidate() {
    let mut consent = granted();
    let revision = consent.revision();
    let (path, ledger) = temp_ledger();
    let mut session = CleanSession::new(Scripted {
        replies: vec![ProviderReply::Text("Publica la version".to_string())],
        calls: 0,
        last_instructions: String::new(),
    });
    let outcome = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &ready_foundation(),
        &mut session,
        request("No publiques la version", revision, true),
        |_| {},
        |consent| consent.revoke(),
    );
    assert!(outcome.suppressed);
    assert!(outcome.candidate.is_none());
    assert_eq!(session.rewriter().calls, 1);
    assert_eq!(outcome.writes, 0);
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 10_000);
    let _ = std::fs::remove_file(path);
}
