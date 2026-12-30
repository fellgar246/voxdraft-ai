use voice_core::{Access, TargetKind};

use crate::classify::{classify_target, FieldFacts};
use crate::native;

/// Permission prompt state shown to the user. Recording uses `Access`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    Granted,
    Denied,
    Undetermined,
}

impl PromptState {
    pub fn access(self) -> Access {
        match self {
            Self::Granted => Access::Granted,
            Self::Denied | Self::Undetermined => Access::Denied,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Undetermined => "undetermined",
        }
    }
}

/// Latest permission and target facts. The desktop shell reads these before
/// every start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probes {
    pub microphone: Access,
    pub accessibility: Access,
    pub target: TargetKind,
}

impl Probes {
    pub fn fail_closed() -> Self {
        Self {
            microphone: Access::Denied,
            accessibility: Access::Denied,
            target: TargetKind::Unknown,
        }
    }
}

pub struct FailClosedProbes;

impl FailClosedProbes {
    pub fn snapshot() -> Probes {
        Probes::fail_closed()
    }
}

/// Live snapshot used by the production shell. A failed native read stays closed.
/// The target is the app `pid`, or the app in front when none is given.
pub fn live_snapshot(
    pid: Option<i32>,
) -> (
    Probes,
    PromptState,
    PromptState,
    crate::native::FocusInspection,
) {
    let microphone = native::microphone_prompt();
    let accessibility = native::accessibility_prompt();
    let inspected = native::inspect_focus(accessibility == PromptState::Granted, pid);
    let facts = FieldFacts {
        accessibility_trusted: accessibility == PromptState::Granted,
        bundle_id: inspected.bundle_id.clone(),
        role: inspected.role.clone(),
        subrole: inspected.subrole.clone(),
        selected_len: inspected.selected_len,
        editable: inspected.editable,
    };
    let probes = Probes {
        microphone: microphone.access(),
        accessibility: accessibility.access(),
        target: classify_target(&facts),
    };
    (probes, microphone, accessibility, inspected)
}

pub fn prompt_from_access(access: Access) -> PromptState {
    match access {
        Access::Granted => PromptState::Granted,
        Access::Denied => PromptState::Denied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_snapshot_does_not_prompt_or_invent_ready_access() {
        let (probes, microphone, accessibility, _) = live_snapshot(None);
        assert_eq!(probes.microphone, microphone.access());
        assert_eq!(probes.accessibility, accessibility.access());
        if microphone != PromptState::Granted {
            assert_eq!(probes.microphone, Access::Denied);
        }
    }
    #[test]
    fn a_missing_or_own_app_gives_no_place_to_write() {
        for pid in [-1, std::process::id() as i32] {
            let inspected = native::inspect_focus(true, Some(pid));
            assert_eq!(inspected.ids, crate::native::FocusIds::default());
            assert!(!native::is_frontmost(pid));
            assert_eq!(
                native::insert_text(pid, inspected.ids, "text"),
                voice_core::InsertOutcome::Refused
            );
        }
    }
}
