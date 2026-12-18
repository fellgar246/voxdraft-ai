//! Consent revisions and an atomic local spend ledger.
//!
//! Paid calls stay disabled. The ledger stores integer micro-USD and never
//! stores transcript text, audio, or credentials. A missing or rejected check
//! leaves local dictation available.

#![forbid(unsafe_code)]

mod consent;
mod gate;
mod ledger;

pub use consent::{Consent, ConsentError};
pub use gate::{attempt_send, prepare, Attempt, Deny, FakeTransport};
pub use ledger::{
    billing_month, Ledger, LedgerError, MonthAccount, Reservation, BUDGET_MICRO_USD,
    PAUSE_MICRO_USD,
};

/// Local dictation does not depend on a cloud profile.
pub fn local_dictation_available() -> bool {
    true
}
