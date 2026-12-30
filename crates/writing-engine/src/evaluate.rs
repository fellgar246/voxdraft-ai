use crate::dictionary::Dictionary;
use crate::modes::{preview_mode, Mode, ModeSwitches};
use crate::review::{review_candidate, Flag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldOutPlan {
    pub mode: Mode,
    pub acceptance_clips_required: u32,
    pub paired_tasks_required: u32,
    pub acceptance_clips_recorded: u32,
    pub paired_tasks_recorded: u32,
    pub counts_as_acceptance: bool,
    pub wider_use_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrozenCase {
    pub id: &'static str,
    pub mode: Mode,
    pub input: &'static str,
    pub expect: &'static str,
}

const FROZEN: &[FrozenCase] = &[
    FrozenCase {
        id: "syn-raw-1",
        mode: Mode::Raw,
        input: "use fast api",
        expect: "use fast api",
    },
    FrozenCase {
        id: "syn-dev-1",
        mode: Mode::Developer,
        input: "use fast api now",
        expect: "use FastAPI now",
    },
    FrozenCase {
        id: "syn-dev-2",
        mode: Mode::Developer,
        input: "see rapidapi today",
        expect: "see rapidapi today",
    },
    FrozenCase {
        id: "syn-pro-1",
        mode: Mode::Professional,
        input: "please review the change",
        expect: "Please review the change.",
    },
    FrozenCase {
        id: "syn-tr-1",
        mode: Mode::Translate,
        input: "Traduce el campo user_id",
        expect: "Translate the field user_id",
    },
];

pub fn held_out_plan(mode: Mode) -> HeldOutPlan {
    HeldOutPlan {
        mode,
        acceptance_clips_required: 100,
        paired_tasks_required: 20,
        acceptance_clips_recorded: 0,
        paired_tasks_recorded: 0,
        counts_as_acceptance: false,
        wider_use_enabled: matches!(mode, Mode::Raw | Mode::Clean),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewriteCase {
    pub id: &'static str,
    pub original: &'static str,
    pub candidate: Option<&'static str>,
    pub expect: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewriteScore {
    pub id: &'static str,
    pub attempted: u32,
    pub faithful: u32,
    pub missing: u32,
    pub critical: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalReport {
    pub attempted: u32,
    pub faithful: u32,
    pub missing: u32,
    pub critical: u32,
    pub paused: bool,
    pub counts_as_acceptance: bool,
}

const REWRITE_CASES: &[RewriteCase] = &[
    RewriteCase {
        id: "syn-rw-1",
        original: "um no borres user_id",
        candidate: Some("no borres user_id"),
        expect: Some("no borres user_id"),
    },
    RewriteCase {
        id: "syn-rw-2",
        original: "Do not delete user_id 3",
        candidate: Some("Delete user 3"),
        expect: Some("Do not delete user_id 3"),
    },
    RewriteCase {
        id: "syn-rw-3",
        original: "No publiques la version",
        candidate: None,
        expect: Some("No publiques la version"),
    },
];

/// A missing candidate is a failed attempt. A changed negation, number, or identifier is critical.
pub fn score_rewrite(case: &RewriteCase) -> RewriteScore {
    let Some(candidate) = case.candidate else {
        return RewriteScore {
            id: case.id,
            attempted: 1,
            faithful: 0,
            missing: 1,
            critical: false,
        };
    };
    let flags = review_candidate(case.original, candidate);
    let critical = flags
        .iter()
        .any(|flag| matches!(flag, Flag::Negation | Flag::Number | Flag::Identifier));
    let matches_expect = case.expect.is_none_or(|expect| candidate == expect);
    RewriteScore {
        id: case.id,
        attempted: 1,
        faithful: u32::from(!critical && matches_expect),
        missing: 0,
        critical,
    }
}

pub fn run_rewrite_eval() -> EvalReport {
    let mut report = EvalReport {
        attempted: 0,
        faithful: 0,
        missing: 0,
        critical: 0,
        paused: false,
        counts_as_acceptance: false,
    };
    for case in REWRITE_CASES {
        let score = score_rewrite(case);
        report.attempted = report.attempted.saturating_add(score.attempted);
        report.faithful = report.faithful.saturating_add(score.faithful);
        report.missing = report.missing.saturating_add(score.missing);
        if score.critical {
            report.critical = report.critical.saturating_add(1);
            report.paused = true;
        }
    }
    report
}

/// Meaning uses attempted rewrites. A missing candidate is already unfaithful.
pub fn meaning_rate_percent(report: &EvalReport) -> Option<u32> {
    report
        .faithful
        .saturating_mul(100)
        .checked_div(report.attempted)
}

/// A meaning pass needs 100 distinct human-reviewed attempts, no critical reversal,
/// and at least 98% faithful. Synthetic fixtures never qualify.
pub fn meaning_pass(report: &EvalReport, distinct_recorded: u32, human_reviewed: bool) -> bool {
    human_reviewed
        && distinct_recorded >= 100
        && report.attempted >= 100
        && report.critical == 0
        && !report.paused
        && report.faithful.saturating_mul(100) >= report.attempted.saturating_mul(98)
}

/// A speech WER figure cannot mark rewrite meaning.
pub fn meaning_from_speech_wer(_wer_percent: u32) -> bool {
    false
}

/// Rewrite quality stays pending while the held-out plan is empty.
pub fn rewrite_quality_pending() -> bool {
    let plan = held_out_plan(Mode::Clean);
    !meaning_pass(&run_rewrite_eval(), plan.acceptance_clips_recorded, false)
}

/// Evidence for one rewrite. Counts only. No original or candidate text.
pub fn rewrite_evidence(score: &RewriteScore) -> String {
    format!(
        "id={} attempted={} faithful={} missing={} critical={}",
        score.id,
        score.attempted,
        score.faithful,
        score.missing,
        u8::from(score.critical)
    )
}

/// Scores the frozen synthetic set only. The result is not an acceptance pass.
pub fn run_frozen(dictionary: &Dictionary) -> Vec<(&'static str, bool)> {
    let switches = ModeSwitches {
        professional: true,
        translate: true,
        developer: true,
    };
    FROZEN
        .iter()
        .map(|case| {
            let preview = preview_mode(case.mode, case.input, dictionary, switches);
            let passed = preview.writes == 0 && preview.candidate.as_deref() == Some(case.expect);
            (case.id, passed)
        })
        .collect()
}
