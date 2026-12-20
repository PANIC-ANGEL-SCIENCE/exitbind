// Defines context-only Work associations on the canonical Goal.
// Association records are bounded to 128 entries; see `src/session_goal.rs`.
//! Bounded, context-only Work membership on the existing canonical Goal.

use serde_json::Value;

pub(crate) const PROTOCOL: u64 = 1;
const MAX_ASSOCIATIONS: usize = 128;
const COMPANION_KIND: &str = "native_session_goal_context";
const VERIFIED_CONTEXT_FIELD: &str = "__verifiedContextOnlyWork";

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    goal_id: String,
    revision: u64,
    event_sha256: String,
    session_key: String,
    host: &'static str,
    owner_project_id: Option<String>,
    owner_identity_sha256: String,
}

impl Candidate {
    pub(crate) fn observes_event(&self, expected: &str) -> bool {
        self.event_sha256 == expected
    }
}

#[derive(Clone, Debug)]
pub(crate) enum WorkContext {
    NotRequested,
    Local,
    Owner(Value),
    Session(Value),
    Unavailable,
    Invalid,
}

/// The owner journal root is returned only when the association was verified
/// against the current native session and its fixed owner record.
pub(crate) struct WorkContextResolution {
    pub(crate) context: WorkContext,
    pub(crate) owner_root: Option<std::path::PathBuf>,
}

mod admission;
mod companion;
mod context;
mod record;
mod successor;

#[cfg(test)]
#[path = "association/tests.rs"]
mod tests;

pub(crate) use admission::{admit, link_prepared_session, link_session, prepare};
pub(super) use companion::validate_companion;
pub(crate) use companion::{
    read_private_companion, write_no_admission, write_private_companion, PrivateCompanionWrite,
};
pub(crate) use context::{
    classify_replacement_scope, context_for_work, context_for_work_readonly,
    context_for_work_with_root, durable_standalone_scope, replacement_scope_projection,
    scope_decision_sha256, selector_conflict_blocks_work, verify_owner_session,
    with_standalone_claim, ReplacementScope,
};
pub(super) use record::{
    entries, for_work, preserve_same_goal, public_record, valid_sha, valid_work, validate_record,
};
pub(crate) use successor::admit_successor;
