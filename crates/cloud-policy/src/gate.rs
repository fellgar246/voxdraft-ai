use crate::consent::Consent;
use crate::ledger::{Ledger, LedgerError, Reservation};

/// Fields a renderer must not be allowed to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub endpoint: Option<String>,
    pub credential_supplied: bool,
    pub role_expires_ms: u64,
    pub now_ms: u64,
    pub rate_expires_ms: u64,
    pub routing_verified: bool,
    pub content_logging: bool,
    pub consent_revision: u64,
    pub request_id: String,
    pub month: String,
    pub amount_micro: i64,
    pub price_version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deny {
    ForgedEndpoint,
    CredentialsRejected,
    ExpiredRole,
    UnverifiedRouting,
    ContentLogging,
    StaleRate,
    ConsentRevoked,
    Budget,
    PaidDisabled,
}

#[derive(Default)]
pub struct FakeTransport {
    pub calls: usize,
}

impl FakeTransport {
    pub fn new() -> Self {
        Self { calls: 0 }
    }
}

pub fn prepare(consent: &Consent, attempt: &Attempt) -> Result<(), Deny> {
    if attempt.endpoint.is_some() {
        return Err(Deny::ForgedEndpoint);
    }
    if attempt.credential_supplied {
        return Err(Deny::CredentialsRejected);
    }
    if attempt.role_expires_ms <= attempt.now_ms {
        return Err(Deny::ExpiredRole);
    }
    if !attempt.routing_verified {
        return Err(Deny::UnverifiedRouting);
    }
    if attempt.content_logging {
        return Err(Deny::ContentLogging);
    }
    if attempt.rate_expires_ms <= attempt.now_ms {
        return Err(Deny::StaleRate);
    }
    if !consent.allows(attempt.consent_revision) {
        return Err(Deny::ConsentRevoked);
    }
    Ok(())
}

/// Reserves the maximum charge, rechecks consent, and does not call the transport.
/// Paid calls are disabled, so an unsent reservation is released.
pub fn attempt_send(
    ledger: &Ledger,
    consent: &mut Consent,
    transport: &FakeTransport,
    attempt: &Attempt,
    before_send: impl FnOnce(&mut Consent),
) -> Result<(), Deny> {
    prepare(consent, attempt)?;
    ledger
        .reserve(&Reservation {
            id: attempt.request_id.clone(),
            month: attempt.month.clone(),
            amount_micro: attempt.amount_micro,
            price_version: attempt.price_version,
        })
        .map_err(map_ledger)?;
    before_send(consent);
    if !consent.allows(attempt.consent_revision) {
        ledger.release(&attempt.request_id).map_err(map_ledger)?;
        return Err(Deny::ConsentRevoked);
    }
    // The fake transport is observable and must stay at zero while paid calls are off.
    let _calls = transport.calls;
    ledger.release(&attempt.request_id).map_err(map_ledger)?;
    Err(Deny::PaidDisabled)
}

fn map_ledger(error: LedgerError) -> Deny {
    match error {
        LedgerError::Budget => Deny::Budget,
        LedgerError::Duplicate | LedgerError::Missing | LedgerError::Unavailable => {
            Deny::PaidDisabled
        }
    }
}
