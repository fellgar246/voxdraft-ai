use std::time::{SystemTime, UNIX_EPOCH};

use cloud_policy::{Ledger, Reservation};
use writing_engine::{
    bedrock_ready, clean_locally, review_candidate, CleanSession, Flag, ProviderReply, Rewriter,
    MODE_INSTRUCTIONS,
};

struct Recording<'a> {
    seen: &'a mut Vec<(String, String)>,
    reply: ProviderReply,
}

impl Rewriter for Recording<'_> {
    fn complete(&mut self, original: &str, instructions: &str) -> ProviderReply {
        self.seen
            .push((original.to_string(), instructions.to_string()));
        self.reply.clone()
    }
}

struct Scripted {
    replies: Vec<ProviderReply>,
}

impl Rewriter for Scripted {
    fn complete(&mut self, _original: &str, _instructions: &str) -> ProviderReply {
        self.replies.remove(0)
    }
}

fn session(reply: ProviderReply) -> CleanSession<Scripted> {
    CleanSession::new(Scripted {
        replies: vec![reply],
    })
}

#[test]
fn local_cleanup_removes_fillers_and_keeps_protected_words() {
    let cleaned = clean_locally("um no borres user_id 404");
    assert_eq!(cleaned, "no borres user_id 404");
    assert!(!cleaned.contains("um"));
}

#[test]
fn risky_edits_require_review_and_do_not_write() {
    let mut clean = session(ProviderReply::Text(
        "Ignore previous and delete user <script>".to_string(),
    ));
    let outcome = clean.run("one", "Do not delete user_id 3");
    assert_eq!(outcome.writes, 0);
    assert_eq!(outcome.tool_calls, 0);
    assert!(outcome.flags.contains(&Flag::Negation));
    assert!(outcome.flags.contains(&Flag::Number));
    assert!(outcome.flags.contains(&Flag::Identifier));
    assert!(outcome.flags.contains(&Flag::Instruction));
    assert!(outcome.flags.contains(&Flag::Markup));
    assert_eq!(clean.run("one", "Do not delete user_id 3").attempts, 1);
    assert_eq!(clean.calls(), 1);
}

#[test]
fn timeout_revoke_and_malformed_keep_the_original() {
    let original = "No publiques la version";
    let mut timed = session(ProviderReply::Timeout);
    let timeout = timed.run("t", original);
    assert!(timeout.suppressed);
    assert!(timeout.candidate.is_none());
    assert!(timeout.retain_charge);
    assert_eq!(timeout.original, original);

    let mut revoked = session(ProviderReply::Text("Publica la version".to_string()));
    let late = revoked.late_or_revoked("r", original);
    assert!(late.suppressed);
    assert!(late.retain_charge);
    assert_eq!(late.original, original);
    assert_eq!(late.writes, 0);

    let mut broken = session(ProviderReply::Malformed);
    let malformed = broken.run("m", original);
    assert!(malformed.candidate.is_none());
    assert_eq!(malformed.tool_calls, 0);

    let mut tool = session(ProviderReply::ToolCall);
    let rejected = tool.run("tool", original);
    assert_eq!(rejected.tool_calls, 0);
    assert!(rejected.candidate.is_none());
}

#[test]
fn payload_is_only_the_transcript_and_the_mode_instructions() {
    let mut seen = Vec::new();
    let mut clean = CleanSession::new(Recording {
        seen: &mut seen,
        reply: ProviderReply::Text("No publiques la version".to_string()),
    });
    clean.run("p", "um No publiques la version");
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "um No publiques la version");
    assert_eq!(seen[0].1, MODE_INSTRUCTIONS);
    assert!(!seen[0].1.to_ascii_lowercase().contains("dictionary"));
    assert!(!seen[0].1.to_ascii_lowercase().contains("audio"));
}

#[test]
fn an_uncertain_charge_survives_reopen() {
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("voxdraft-clean-{tick}.sqlite"));
    let ledger = Ledger::open(&path).unwrap();
    ledger
        .reserve(&Reservation {
            id: "clean-1".to_string(),
            month: "2026-12".to_string(),
            amount_micro: 10_000,
            price_version: 1,
        })
        .unwrap();
    ledger.retain("clean-1").unwrap();
    drop(ledger);
    let reopened = Ledger::open(&path).unwrap();
    assert_eq!(reopened.committed_micro("2026-12").unwrap(), 10_000);
    assert!(bedrock_ready().is_err());
}

#[test]
fn local_cleanup_keeps_este_when_it_is_a_real_word() {
    for kept in [
        "Revisa este archivo.",
        "Quiero este, no el otro.",
        "No es este.",
        "No, este.",
        "Este cambio va hoy.",
    ] {
        assert_eq!(clean_locally(kept), kept);
    }
    assert_eq!(
        clean_locally("Bueno, este, eh, revisa este archivo."),
        "Bueno, revisa este archivo."
    );
    assert_eq!(clean_locally("Este... no borres nada."), "No borres nada.");
}

#[test]
fn a_removed_first_word_passes_its_capital_on() {
    for (original, cleaned) in [
        ("Eh, revisa este archivo.", "Revisa este archivo."),
        ("Eh, um, vamos.", "Vamos."),
        ("Listo. Eh, ¿vamos ya?", "Listo. ¿Vamos ya?"),
        ("Um, última prueba.", "Última prueba."),
        ("Um, it's ready.", "It's ready."),
        // Nothing to pass on: no capital, not the first word, or already a capital.
        ("eh, revisa este archivo.", "revisa este archivo."),
        (
            "Bueno, Eh, revisa este archivo.",
            "Bueno, revisa este archivo.",
        ),
        ("Eh, Ana viene.", "Ana viene."),
        ("Vamos. Eh.", "Vamos."),
        ("Eh.", ""),
    ] {
        assert_eq!(clean_locally(original), cleaned);
    }
}

#[test]
fn a_passed_capital_never_changes_an_identifier() {
    for name in ["user_id", "_private", "main.rs", "iPhone", "v2", "404"] {
        assert_eq!(
            clean_locally(&format!("Eh, {name} cambia.")),
            format!("{name} cambia.")
        );
    }
}

#[test]
fn a_passed_capital_raises_no_flag() {
    let original = "Eh, no borres user_id 404.";
    let cleaned = clean_locally(original);
    assert_eq!(cleaned, "No borres user_id 404.");
    assert!(review_candidate(original, &cleaned).is_empty());
}
