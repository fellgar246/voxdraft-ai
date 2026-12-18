use speech_engine::{
    accumulate, choose, evidence_line, record_timing, score_clip, technical_hits, wer_ratio,
    word_error, BenchReport, ModelChoice, ModelId, Timing, TUNING_CLIPS,
};

#[test]
fn wer_keeps_accents_and_negations_and_ignores_case_and_punctuation() {
    assert_eq!(
        word_error(
            "No publiques la versión todavía.",
            "no publiques la versión todavía"
        ),
        (0, 5)
    );
    assert_eq!(wer_ratio("No borres nada.", "No borres nada."), Some(0.0));
    let (edits, words) = word_error("No borres nada.", "Borres nada.");
    assert_eq!(words, 3);
    assert!(edits >= 1);
}

#[test]
fn technical_accuracy_is_case_sensitive_before_wer_normalisation() {
    assert_eq!(technical_hits("Usa user_id ahora.", &["user_id"]), (1, 1));
    assert_eq!(technical_hits("Usa user id ahora.", &["user_id"]), (0, 1));
    assert_eq!(
        word_error("Usa user_id ahora.", "Usa user id ahora."),
        (0, 4)
    );
    assert_eq!(
        technical_hits("Agrega FastAPI y PostgreSQL.", &["FastAPI", "PostgreSQL"]),
        (2, 2)
    );
    assert_eq!(
        technical_hits("Agrega fastapi y PostgreSQL.", &["FastAPI", "PostgreSQL"]),
        (1, 2)
    );
}

#[test]
fn a_ten_clip_or_synthetic_run_is_not_acceptance_and_chooses_no_model() {
    let mut report = BenchReport::pending();
    assert_eq!(report.choice, ModelChoice::Pending);
    assert!(!report.counts_as_acceptance);
    assert!(speech_engine::pilot_pending());

    let clip = score_clip(
        "tune-08",
        ModelId::Base,
        "Usa user_id como parámetro.",
        "Usa user_id como parámetro.",
        &["user_id"],
    );
    accumulate(&mut report, &clip);
    let line = evidence_line(&clip);
    assert!(line.contains("clip=tune-08"));
    assert!(line.contains("model=base"));
    assert!(!line.contains("user_id"));
    assert!(!line.contains("parámetro"));
    assert_eq!(choose(&report), ModelChoice::Pending);
    assert!(!report.counts_as_acceptance);
    assert_eq!(report.small.clips, 0);
}

#[test]
fn base_and_small_stay_in_separate_records() {
    let mut report = BenchReport::pending();
    accumulate(
        &mut report,
        &score_clip("tune-01", ModelId::Base, "Hola Ana.", "Hola Ana.", &["Ana"]),
    );
    accumulate(
        &mut report,
        &score_clip(
            "tune-01",
            ModelId::Small,
            "Hola Ana.",
            "Hola Ana.",
            &["Ana"],
        ),
    );
    assert_eq!(report.base.clips, 1);
    assert_eq!(report.small.clips, 1);
    assert_eq!(report.clips_recorded, 1);
    assert_eq!(report.choice, ModelChoice::Pending);
}

#[test]
fn ten_tuning_clips_with_timings_still_choose_no_model() {
    let mut report = BenchReport::pending();
    for clip_id in TUNING_CLIPS {
        accumulate(
            &mut report,
            &score_clip(clip_id, ModelId::Base, "Hola Ana.", "Hola Ana.", &["Ana"]),
        );
        accumulate(
            &mut report,
            &score_clip(clip_id, ModelId::Small, "Hola Ana.", "Hola Ana.", &["Ana"]),
        );
    }
    let timing = Timing {
        cold_load_ms: 10,
        warm_decode_ms: 20,
        peak_memory_bytes: 30,
        release_to_preview_ms: 40,
    };
    record_timing(&mut report, ModelId::Base, timing);
    record_timing(&mut report, ModelId::Small, timing);
    assert_eq!(report.clips_recorded, 10);
    assert_eq!(report.base.timing, Some(timing));
    assert_eq!(report.small.timing, Some(timing));
    assert_eq!(choose(&report), ModelChoice::Pending);
    assert!(!report.counts_as_acceptance);
    assert!(speech_engine::pilot_pending());
}
