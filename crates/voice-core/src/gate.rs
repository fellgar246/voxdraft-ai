/// Permission and target facts supplied by a platform adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Granted,
    Denied,
}

/// What the shell knows about the focused field before capture opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Eligible,
    Unknown,
    Secure,
    Excluded,
    Terminal,
    Selection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartIntent {
    Shortcut,
    DeliberatePreview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartGate {
    pub microphone: Access,
    pub accessibility: Access,
    pub target: TargetKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartBlock {
    MicrophoneDenied,
    SecureField,
    ExcludedApp,
    NeedsDeliberatePreview,
    AccessibilityDenied,
}

/// `Forced` sessions stay on this Mac. Cloud dispatch is not allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalMode {
    Standard,
    Forced,
}

pub fn authorise_start(intent: StartIntent, gate: StartGate) -> Result<LocalMode, StartBlock> {
    if gate.microphone == Access::Denied {
        return Err(StartBlock::MicrophoneDenied);
    }
    match gate.target {
        TargetKind::Secure => return Err(StartBlock::SecureField),
        TargetKind::Excluded => return Err(StartBlock::ExcludedApp),
        TargetKind::Unknown | TargetKind::Terminal | TargetKind::Selection => {
            if intent != StartIntent::DeliberatePreview {
                return Err(StartBlock::NeedsDeliberatePreview);
            }
            return Ok(LocalMode::Forced);
        }
        TargetKind::Eligible => {}
    }
    if gate.accessibility == Access::Denied && intent != StartIntent::DeliberatePreview {
        return Err(StartBlock::AccessibilityDenied);
    }
    if intent == StartIntent::DeliberatePreview || gate.accessibility == Access::Denied {
        Ok(LocalMode::Forced)
    } else {
        Ok(LocalMode::Standard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate(microphone: Access, accessibility: Access, target: TargetKind) -> StartGate {
        StartGate {
            microphone,
            accessibility,
            target,
        }
    }

    #[test]
    fn shortcut_on_an_eligible_field_is_a_normal_start() {
        let decision = authorise_start(
            StartIntent::Shortcut,
            gate(Access::Granted, Access::Granted, TargetKind::Eligible),
        );
        assert_eq!(decision, Ok(LocalMode::Standard));
    }

    #[test]
    fn sensitive_targets_block_both_intents() {
        for target in [TargetKind::Secure, TargetKind::Excluded] {
            for intent in [StartIntent::Shortcut, StartIntent::DeliberatePreview] {
                assert!(
                    authorise_start(intent, gate(Access::Granted, Access::Granted, target))
                        .is_err()
                );
            }
        }
    }
}
