//! Clean mode compares one candidate with the original and never writes it.
//! Frozen rewrite scores stay pending as acceptance. A meaning pass stays
//! refused until 100 distinct human-reviewed attempts exist.
//!
//! The default build has no cloud adapter. The `bedrock` feature still refuses
//! a live call. Responses used in tests are supplied by the caller. A cloud
//! Clean attempt stays behind consent, the AWS foundation, and the ledger.

#![forbid(unsafe_code)]

mod clean;
mod dictionary;
mod evaluate;
mod gated;
mod modes;
mod review;

pub use clean::{clean_locally, MODE_INSTRUCTIONS};
pub use dictionary::{apply_dictionary, Dictionary, DictionaryError};
pub use evaluate::{
    held_out_plan, meaning_from_speech_wer, meaning_pass, meaning_rate_percent, rewrite_evidence,
    rewrite_quality_pending, run_frozen, run_rewrite_eval, score_rewrite, EvalReport, FrozenCase,
    HeldOutPlan, RewriteCase, RewriteScore,
};
pub use gated::{attempt_cloud_clean, CloudCleanRequest};
pub use modes::{preview_mode, Mode, ModePreview, ModeSwitches};
pub use review::{adds_commitment, review_candidate, Flag};

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewriteOutcome {
    pub original: String,
    pub candidate: Option<String>,
    pub flags: Vec<Flag>,
    pub suppressed: bool,
    pub retain_charge: bool,
    pub writes: u32,
    pub tool_calls: u32,
    pub attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderReply {
    Text(String),
    Timeout,
    ToolCall,
    Malformed,
}

pub trait Rewriter {
    fn complete(&mut self, original: &str, instructions: &str) -> ProviderReply;
}

#[derive(Default)]
pub struct CleanSession<R> {
    rewriter: R,
    seen: BTreeMap<String, RewriteOutcome>,
    calls: u32,
}

impl<R: Rewriter> CleanSession<R> {
    pub fn new(rewriter: R) -> Self {
        Self {
            rewriter,
            seen: BTreeMap::new(),
            calls: 0,
        }
    }

    pub fn calls(&self) -> u32 {
        self.calls
    }

    pub fn rewriter(&self) -> &R {
        &self.rewriter
    }

    /// One provider attempt. A repeated id returns the stored outcome.
    pub fn run(&mut self, request_id: &str, original: &str) -> RewriteOutcome {
        if let Some(previous) = self.seen.get(request_id) {
            return previous.clone();
        }
        self.calls = self.calls.saturating_add(1);
        let reply = self.rewriter.complete(original, MODE_INSTRUCTIONS);
        let outcome = decide(original, reply);
        self.seen.insert(request_id.to_string(), outcome.clone());
        outcome
    }

    /// A response that arrives after cancel or revocation does not replace the original.
    pub fn late_or_revoked(&mut self, request_id: &str, original: &str) -> RewriteOutcome {
        let outcome = RewriteOutcome {
            original: original.to_string(),
            candidate: None,
            flags: Vec::new(),
            suppressed: true,
            retain_charge: true,
            writes: 0,
            tool_calls: 0,
            attempts: 1,
        };
        self.seen.insert(request_id.to_string(), outcome.clone());
        self.calls = self.calls.saturating_add(1);
        outcome
    }
}

fn decide(original: &str, reply: ProviderReply) -> RewriteOutcome {
    let base = RewriteOutcome {
        original: original.to_string(),
        candidate: None,
        flags: Vec::new(),
        suppressed: true,
        retain_charge: false,
        writes: 0,
        tool_calls: 0,
        attempts: 1,
    };
    match reply {
        ProviderReply::Timeout => RewriteOutcome {
            retain_charge: true,
            ..base
        },
        ProviderReply::ToolCall | ProviderReply::Malformed => base,
        ProviderReply::Text(text) => {
            if malformed(&text) {
                return base;
            }
            let flags = review_candidate(original, &text);
            RewriteOutcome {
                candidate: Some(text),
                flags,
                suppressed: false,
                ..base
            }
        }
    }
}

fn malformed(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty()
        || trimmed.len() > 8_000
        || trimmed.starts_with('{')
        || trimmed.contains("tool_use")
        || trimmed.contains("function_call")
}

/// The optional cloud feature does not open a network connection.
#[cfg(feature = "bedrock")]
pub fn bedrock_ready() -> Result<(), &'static str> {
    Err("paid calls are disabled")
}

#[cfg(not(feature = "bedrock"))]
pub fn bedrock_ready() -> Result<(), &'static str> {
    Err("cloud rewrite is not enabled")
}
