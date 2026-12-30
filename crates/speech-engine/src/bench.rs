use crate::install::{ModelId, Timing};
use crate::score::{technical_hits, word_error};

pub const TUNING_CLIPS: [&str; 10] = [
    "tune-01", "tune-02", "tune-03", "tune-04", "tune-05", "tune-06", "tune-07", "tune-08",
    "tune-09", "tune-10",
];

/// Acceptance needs 100 distinct clips. The ten tuning IDs stay outside that set.
pub const ACCEPTANCE_CLIPS: u8 = 100;
pub const TECHNICAL_OCCURRENCES: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelChoice {
    Pending,
    PreferBase,
    PreferSmall,
    Neither,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipScore {
    pub clip_id: &'static str,
    pub model: ModelId,
    pub reference_words: u32,
    pub edits: u32,
    pub protected_expected: u32,
    pub protected_correct: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelScore {
    pub model: ModelId,
    pub clips: u8,
    pub reference_words: u32,
    pub edits: u32,
    pub protected_expected: u32,
    pub protected_correct: u32,
    pub timing: Option<Timing>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BenchReport {
    pub base: ModelScore,
    pub small: ModelScore,
    pub clips_recorded: u8,
    pub choice: ModelChoice,
    pub counts_as_acceptance: bool,
}

impl BenchReport {
    pub fn pending() -> Self {
        Self {
            base: ModelScore {
                model: ModelId::Base,
                ..ModelScore::empty()
            },
            small: ModelScore {
                model: ModelId::Small,
                ..ModelScore::empty()
            },
            clips_recorded: 0,
            choice: ModelChoice::Pending,
            counts_as_acceptance: false,
        }
    }

    pub fn wer(&self, model: ModelId) -> Option<f64> {
        let score = self.score(model);
        if score.reference_words == 0 {
            None
        } else {
            Some(f64::from(score.edits) / f64::from(score.reference_words))
        }
    }

    fn score(&self, model: ModelId) -> &ModelScore {
        match model {
            ModelId::Base => &self.base,
            ModelId::Small => &self.small,
        }
    }
}

impl ModelScore {
    fn empty() -> Self {
        Self {
            model: ModelId::Base,
            clips: 0,
            reference_words: 0,
            edits: 0,
            protected_expected: 0,
            protected_correct: 0,
            timing: None,
        }
    }
}

pub fn score_clip(
    clip_id: &'static str,
    model: ModelId,
    reference: &str,
    hypothesis: &str,
    protected: &[&str],
) -> ClipScore {
    let (edits, reference_words) = word_error(reference, hypothesis);
    let (protected_correct, protected_expected) = technical_hits(hypothesis, protected);
    ClipScore {
        clip_id,
        model,
        reference_words,
        edits,
        protected_expected,
        protected_correct,
    }
}

pub fn accumulate(report: &mut BenchReport, clip: &ClipScore) {
    let slot = match clip.model {
        ModelId::Base => &mut report.base,
        ModelId::Small => &mut report.small,
    };
    slot.clips = slot.clips.saturating_add(1);
    slot.reference_words = slot.reference_words.saturating_add(clip.reference_words);
    slot.edits = slot.edits.saturating_add(clip.edits);
    slot.protected_expected = slot
        .protected_expected
        .saturating_add(clip.protected_expected);
    slot.protected_correct = slot
        .protected_correct
        .saturating_add(clip.protected_correct);
    report.clips_recorded = report.base.clips.min(report.small.clips);
    report.choice = choose(report);
    report.counts_as_acceptance = false;
}

/// Attach device timings without mixing them into the WER counts.
pub fn record_timing(report: &mut BenchReport, model: ModelId, timing: Timing) {
    match model {
        ModelId::Base => report.base.timing = Some(timing),
        ModelId::Small => report.small.timing = Some(timing),
    }
    report.choice = choose(report);
    report.counts_as_acceptance = false;
}

/// A ten-clip smoke run never chooses a model. Missing device scores stay pending.
pub fn choose(_report: &BenchReport) -> ModelChoice {
    ModelChoice::Pending
}

/// A WER pass needs the 100-clip acceptance set. Synthetic and ten-clip scores stay refused.
pub fn wer_pass(report: &BenchReport, model: ModelId) -> bool {
    report.clips_recorded >= ACCEPTANCE_CLIPS
        && report.score(model).clips >= ACCEPTANCE_CLIPS
        && report.wer(model).is_some_and(|wer| wer < 0.10)
}

/// Technical accuracy needs 100 labelled occurrences on the acceptance set.
pub fn technical_pass(report: &BenchReport, model: ModelId) -> bool {
    let score = report.score(model);
    report.clips_recorded >= ACCEPTANCE_CLIPS
        && score.protected_expected >= TECHNICAL_OCCURRENCES
        && score.protected_correct.saturating_mul(100)
            >= score.protected_expected.saturating_mul(95)
}

/// Speech quality stays pending until the acceptance evidence exists.
pub fn speech_quality_pending() -> bool {
    true
}

/// Warm latency stays pending until 100 acceptance clips carry release-to-preview timings.
pub fn latency_pass(report: &BenchReport, model: ModelId) -> bool {
    report.clips_recorded >= ACCEPTANCE_CLIPS
        && report.score(model).clips >= ACCEPTANCE_CLIPS
        && report.score(model).timing.is_some_and(|timing| {
            timing.release_to_preview_ms > 0 && timing.release_to_preview_ms < 800
        })
}

/// Device close timing stays pending until a packaged run is observed.
pub fn close_timing_pending() -> bool {
    true
}

/// Evidence for one clip. Counts only. No transcript text.
pub fn evidence_line(clip: &ClipScore) -> String {
    format!(
        "clip={} model={} words={} edits={} protected={}/{}",
        clip.clip_id,
        clip.model.as_str(),
        clip.reference_words,
        clip.edits,
        clip.protected_correct,
        clip.protected_expected
    )
}
