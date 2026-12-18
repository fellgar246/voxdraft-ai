/// Current command contract. Unknown versions are rejected.
pub const PROTOCOL_VERSION: u32 = 1;

/// Identity of one dictation interaction. Allocated by the coordinator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(u64);

impl SessionId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

/// Operation generation carried by in-flight work.
///
/// Completions whose generation does not match the session are stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Generation(u64);

impl Generation {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }

    pub(crate) fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Monotonic session revision used to reject stale commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Revision(u64);

impl Revision {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }

    pub(crate) fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Lifecycle of the single active session. Absence of a session is idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Recording,
    Decoding,
    Reviewing,
    Rewriting,
    Committing,
}

impl Phase {
    /// Cancellation can still drop the session before an external write starts.
    pub fn is_pre_commit(self) -> bool {
        matches!(
            self,
            Phase::Recording | Phase::Decoding | Phase::Reviewing | Phase::Rewriting
        )
    }
}

/// One authorised write. The coordinator calls the inserter only after this exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteClaim {
    session_id: SessionId,
    generation: Generation,
}

impl WriteClaim {
    pub(crate) fn new(session_id: SessionId, generation: Generation) -> Self {
        Self {
            session_id,
            generation,
        }
    }

    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub fn generation(&self) -> Generation {
        self.generation
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub(crate) id: SessionId,
    pub(crate) generation: Generation,
    pub(crate) revision: Revision,
    pub(crate) phase: Phase,
    pub(crate) updated_ms: u64,
    pub(crate) accepted_final: Option<String>,
    pub(crate) write_claim: Option<WriteClaim>,
    pub(crate) write_blocked: bool,
    pub(crate) capture_open: bool,
    pub(crate) local_only: bool,
    pub(crate) focus: Option<crate::delivery::FocusSnapshot>,
    pub(crate) copy_only: bool,
    pub(crate) review_warning: bool,
}

impl Session {
    pub(crate) fn start(id: SessionId, now_ms: u64, local_only: bool) -> Self {
        Self {
            id,
            generation: Generation::new(1),
            revision: Revision::new(1),
            phase: Phase::Recording,
            updated_ms: now_ms,
            accepted_final: None,
            write_claim: None,
            write_blocked: false,
            capture_open: true,
            local_only,
            focus: None,
            copy_only: false,
            review_warning: false,
        }
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn updated_ms(&self) -> u64 {
        self.updated_ms
    }

    pub fn accepted_final(&self) -> Option<&str> {
        self.accepted_final.as_deref()
    }

    pub fn write_claim(&self) -> Option<&WriteClaim> {
        self.write_claim.as_ref()
    }

    pub fn write_blocked(&self) -> bool {
        self.write_blocked
    }

    pub fn local_only(&self) -> bool {
        self.local_only
    }

    pub fn copy_only(&self) -> bool {
        self.copy_only
    }

    pub fn review_warning(&self) -> bool {
        self.review_warning
    }
}
