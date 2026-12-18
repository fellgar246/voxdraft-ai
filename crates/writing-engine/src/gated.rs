use cloud_policy::{inspect, Consent, Foundation, Ledger, Reservation};

use crate::clean::clean_locally;
use crate::{CleanSession, RewriteOutcome, Rewriter};

pub struct CloudCleanRequest<'a> {
    pub request_id: &'a str,
    pub original: &'a str,
    pub month: &'a str,
    pub amount_micro: i64,
    pub price_version: i64,
    pub consent_revision: u64,
    pub paid_enabled: bool,
    pub rewrite_paused: bool,
}

/// Gate a Clean rewrite. Production keeps `paid_enabled` false and places no call.
pub fn attempt_cloud_clean<R: Rewriter>(
    ledger: &Ledger,
    consent: &mut Consent,
    foundation: &Foundation,
    session: &mut CleanSession<R>,
    request: CloudCleanRequest<'_>,
    before_send: impl FnOnce(&mut Consent),
    after_send: impl FnOnce(&mut Consent),
) -> RewriteOutcome {
    if !request.paid_enabled
        || request.rewrite_paused
        || inspect(foundation).is_err()
        || !consent.allows(request.consent_revision)
    {
        return refused(request.original);
    }
    match ledger.reserve(&Reservation {
        id: request.request_id.to_string(),
        month: request.month.to_string(),
        amount_micro: request.amount_micro,
        price_version: request.price_version,
    }) {
        Ok(()) => {}
        Err(cloud_policy::LedgerError::Duplicate) => {
            return session.run(request.request_id, request.original);
        }
        Err(_) => return refused(request.original),
    }
    before_send(consent);
    if !consent.allows(request.consent_revision) {
        let _ = ledger.release(request.request_id);
        return refused(request.original);
    }
    let outcome = session.run(request.request_id, request.original);
    after_send(consent);
    if !consent.allows(request.consent_revision) {
        let _ = ledger.retain(request.request_id);
        return session.late_or_revoked(request.request_id, request.original);
    }
    if outcome.retain_charge || outcome.suppressed {
        let _ = ledger.retain(request.request_id);
        return outcome;
    }
    let _ = ledger.settle(request.request_id, request.amount_micro);
    outcome
}

fn refused(original: &str) -> RewriteOutcome {
    RewriteOutcome {
        original: original.to_string(),
        candidate: Some(clean_locally(original)),
        flags: Vec::new(),
        suppressed: true,
        retain_charge: false,
        writes: 0,
        tool_calls: 0,
        attempts: 0,
    }
}
