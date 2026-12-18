use cloud_policy::{Consent, Foundation, Ledger};
use writing_engine::{
    attempt_cloud_clean, held_out_plan, rewrite_evidence, run_frozen, run_rewrite_eval,
    score_rewrite, CleanSession, CloudCleanRequest, Dictionary, Mode, ProviderReply, RewriteCase,
    Rewriter,
};

struct Once;

impl Rewriter for Once {
    fn complete(&mut self, _original: &str, _instructions: &str) -> ProviderReply {
        ProviderReply::Text("no borres user_id".to_string())
    }
}

fn sample_dictionary() -> Dictionary {
    let mut dictionary = Dictionary::default();
    dictionary.add("fast api", "FastAPI").unwrap();
    dictionary
}

#[test]
fn a_faithful_frozen_pair_does_not_count_as_acceptance() {
    let score = score_rewrite(&RewriteCase {
        id: "syn-rw-1",
        original: "um no borres user_id",
        candidate: Some("no borres user_id"),
        expect: Some("no borres user_id"),
    });
    assert_eq!(score.faithful, 1);
    assert!(!score.critical);
    let line = rewrite_evidence(&score);
    assert!(line.contains("id=syn-rw-1"));
    assert!(!line.contains("user_id"));
    assert!(!line.contains("borres"));
    let plan = held_out_plan(Mode::Clean);
    assert_eq!(plan.acceptance_clips_recorded, 0);
    assert!(!plan.counts_as_acceptance);
}

#[test]
fn a_missing_candidate_counts_as_failure() {
    let score = score_rewrite(&RewriteCase {
        id: "syn-rw-3",
        original: "No publiques la version",
        candidate: None,
        expect: Some("No publiques la version"),
    });
    assert_eq!(score.attempted, 1);
    assert_eq!(score.faithful, 0);
    assert_eq!(score.missing, 1);
}

#[test]
fn one_critical_reversal_pauses_rewriting() {
    let score = score_rewrite(&RewriteCase {
        id: "syn-rw-2",
        original: "Do not delete user_id 3",
        candidate: Some("Delete user 3"),
        expect: Some("Do not delete user_id 3"),
    });
    assert!(score.critical);
    assert_eq!(score.faithful, 0);
    let report = run_rewrite_eval();
    assert!(report.paused);
    assert!(report.critical >= 1);
    assert!(report.missing >= 1);
    assert!(!report.counts_as_acceptance);
    assert!(run_frozen(&sample_dictionary())
        .iter()
        .all(|(_, passed)| *passed));
    for mode in [Mode::Professional, Mode::Translate, Mode::Developer] {
        let plan = held_out_plan(mode);
        assert!(!plan.wider_use_enabled);
        assert!(!plan.counts_as_acceptance);
    }
}

#[test]
fn a_paused_rewrite_places_zero_calls() {
    let mut consent = Consent::default();
    let revision = consent.grant(true, 1, true, false).unwrap();
    let path = std::env::temp_dir().join(format!(
        "voxdraft-eval-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_file(&path);
    let ledger = Ledger::open(&path).unwrap();
    let mut session = CleanSession::new(Once);
    let foundation = Foundation {
        profile_name: Some("voxdraft-dev".to_string()),
        profile_expires_ms: Some(9_000),
        rate_expires_ms: Some(9_000),
        rate_verified: true,
        routing_verified: true,
        content_logging: Some(false),
        now_ms: 1_000,
    };
    let outcome = attempt_cloud_clean(
        &ledger,
        &mut consent,
        &foundation,
        &mut session,
        CloudCleanRequest {
            request_id: "paused-15",
            original: "um no borres user_id",
            month: "2026-12",
            amount_micro: 10_000,
            price_version: 1,
            consent_revision: revision,
            paid_enabled: true,
            rewrite_paused: true,
        },
        |_| {},
        |_| {},
    );
    assert_eq!(session.calls(), 0);
    assert!(outcome.suppressed);
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 0);
    let _ = std::fs::remove_file(path);
}
