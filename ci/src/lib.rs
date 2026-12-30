//! Selective continuous-integration classification.
//!
//! The library is pure. The `voxdraft-ci` binary reads a Git diff and fails
//! closed when the merge base or the patch cannot be trusted.

#![forbid(unsafe_code)]

mod aggregate;
mod classify;
mod diff;
mod distribution;
#[cfg(test)]
mod foundation;
mod package;
mod public;
mod scope;
mod workflow;

pub use aggregate::{aggregate, AggregateDecision, JobStatus, LaneReport};
pub use classify::{
    classify, is_allowlisted_doc, lanes_for_path, Classification, ClassifyError, DiffInput, Lane,
    PathChange,
};
pub use diff::{parse_diff_z, DiffParseError};
pub use distribution::{check_distribution, signature_kind_from_codesign, DistributionEvidence};
pub use package::{check_package_inputs, forbidden_bundle_path};
pub use public::{forbidden_public_path, scan_public};
pub use scope::{portable_scope, PortablePackage, PortableScope};
pub use workflow::check_workflow;

pub const WORKFLOW_YML: &str = include_str!("../../.github/workflows/ci.yml");
pub const RUST_TOOLCHAIN_TOML: &str = include_str!("../../rust-toolchain.toml");
