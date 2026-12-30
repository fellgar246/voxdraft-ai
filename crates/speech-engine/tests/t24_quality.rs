use speech_engine::{
    accumulate, choose, close_timing_pending, latency_pass, record_timing, score_clip,
    speech_quality_pending, technical_pass, wer_pass, BenchReport, ModelChoice, ModelId, Timing,
    ACCEPTANCE_CLIPS, TUNING_CLIPS,
};

#[test]
fn a_perfect_frozen_pair_is_not_a_wer_or_technical_pass() {
    let mut report = BenchReport::pending();
    accumulate(
        &mut report,
        &score_clip(
            "tune-08",
            ModelId::Base,
            "Usa user_id como parámetro.",
            "Usa user_id como parámetro.",
            &["user_id"],
        ),
    );
    assert_eq!(report.wer(ModelId::Base), Some(0.0));
    assert!(!wer_pass(&report, ModelId::Base));
    assert!(!technical_pass(&report, ModelId::Base));
    assert_eq!(choose(&report), ModelChoice::Pending);
    assert!(speech_quality_pending());
    assert!(speech_engine::pilot_pending());
}

#[test]
fn ten_tuning_clips_still_claim_no_wer_pass_and_choose_no_model() {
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
    assert_eq!(report.clips_recorded, 10);
    assert!(report.clips_recorded < ACCEPTANCE_CLIPS);
    assert!(!wer_pass(&report, ModelId::Base));
    assert!(!wer_pass(&report, ModelId::Small));
    assert!(!technical_pass(&report, ModelId::Base));
    assert!(!technical_pass(&report, ModelId::Small));
    assert_eq!(choose(&report), ModelChoice::Pending);
    assert!(!report.counts_as_acceptance);
}

#[test]
fn a_synthetic_or_ten_clip_timing_is_not_a_latency_pass() {
    let mut report = BenchReport::pending();
    for clip_id in TUNING_CLIPS {
        accumulate(
            &mut report,
            &score_clip(clip_id, ModelId::Base, "Hola Ana.", "Hola Ana.", &["Ana"]),
        );
    }
    record_timing(
        &mut report,
        ModelId::Base,
        Timing {
            cold_load_ms: 10,
            warm_decode_ms: 20,
            peak_memory_bytes: 30,
            release_to_preview_ms: 40,
        },
    );
    assert!(!latency_pass(&report, ModelId::Base));
    assert!(close_timing_pending());
    assert!(speech_engine::pilot_pending());
}
