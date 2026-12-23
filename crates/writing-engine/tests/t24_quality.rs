use writing_engine::{
    held_out_plan, meaning_from_speech_wer, meaning_pass, meaning_rate_percent,
    rewrite_quality_pending, run_rewrite_eval, score_rewrite, EvalReport, Mode, RewriteCase,
};

#[test]
fn a_faithful_frozen_pair_is_not_a_meaning_pass() {
    let score = score_rewrite(&RewriteCase {
        id: "syn-rw-1",
        original: "um no borres user_id",
        candidate: Some("no borres user_id"),
        expect: Some("no borres user_id"),
    });
    assert_eq!(score.faithful, 1);
    let report = EvalReport {
        attempted: score.attempted,
        faithful: score.faithful,
        missing: score.missing,
        critical: 0,
        paused: false,
        counts_as_acceptance: false,
    };
    assert_eq!(meaning_rate_percent(&report), Some(100));
    assert!(!meaning_pass(&report, 1, true));
    assert!(!meaning_pass(&report, 100, false));
    let plan = held_out_plan(Mode::Clean);
    assert_eq!(plan.acceptance_clips_recorded, 0);
    assert!(!plan.counts_as_acceptance);
    assert!(rewrite_quality_pending());
}

#[test]
fn a_missing_candidate_lowers_meaning_and_stays_unclaimed() {
    let score = score_rewrite(&RewriteCase {
        id: "syn-rw-3",
        original: "No publiques la version",
        candidate: None,
        expect: Some("No publiques la version"),
    });
    assert_eq!(score.missing, 1);
    assert_eq!(score.faithful, 0);
    let report = run_rewrite_eval();
    assert!(report.missing >= 1);
    assert!(meaning_rate_percent(&report).is_some_and(|rate| rate < 98));
    assert!(!meaning_pass(&report, report.attempted, true));
}

#[test]
fn one_critical_reversal_blocks_a_meaning_pass() {
    let report = run_rewrite_eval();
    assert!(report.paused);
    assert!(report.critical >= 1);
    assert!(!meaning_pass(&report, 100, true));
    assert!(!report.counts_as_acceptance);
}

#[test]
fn a_speech_wer_figure_cannot_mark_rewrite_meaning() {
    assert!(!meaning_from_speech_wer(0));
    assert!(!meaning_from_speech_wer(5));
    for mode in [Mode::Professional, Mode::Translate, Mode::Developer] {
        let plan = held_out_plan(mode);
        assert!(!plan.wider_use_enabled);
        assert!(!plan.counts_as_acceptance);
        assert_eq!(plan.paired_tasks_recorded, 0);
    }
}
