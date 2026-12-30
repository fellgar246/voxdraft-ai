//! Consent revisions and an atomic local spend ledger.
//!
//! Paid calls stay disabled. The ledger stores integer micro-USD and never
//! stores transcript text, audio, or credentials. A missing or rejected check
//! leaves local dictation available. The AWS foundation inspects a profile name
//! and a dated snapshot. It opens no socket and never copies a secret.

#![forbid(unsafe_code)]

mod consent;
mod foundation;
mod gate;
mod ledger;

pub use consent::{Consent, ConsentError};
pub use foundation::{
    discover_profile_name, inspect, load_foundation, parse_foundation,
    planning_rates_are_unverified, Foundation, FoundationDeny, FoundationStatus, CANDIDATE_MODEL,
    CANDIDATE_REGION,
};

/// Live AWS dispatch stays closed in this build.
pub fn live_dispatch_allowed(_foundation: &Foundation) -> bool {
    false
}
pub use gate::{attempt_send, prepare, Attempt, Deny, FakeTransport};
pub use ledger::{
    billing_month, Ledger, LedgerError, MonthAccount, Reservation, BUDGET_MICRO_USD,
    PAUSE_MICRO_USD,
};

/// Local dictation does not depend on a cloud profile.
pub fn local_dictation_available() -> bool {
    true
}
