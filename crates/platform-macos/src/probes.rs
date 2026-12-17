use voice_core::{Access, TargetKind};

/// Latest permission and target facts. The desktop shell reads these before
/// every start. The macOS build keeps the fail-closed values until a physical
/// permission check is wired.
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
