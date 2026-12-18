use crate::dictionary::Dictionary;
use crate::modes::{preview_mode, Mode, ModeSwitches};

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
