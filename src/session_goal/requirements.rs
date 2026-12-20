// Manages named requirements in the canonical Goal stream.
// Bounds requirement source bytes; see `src/session_goal.rs`.
//! Agreed named requirements in the existing canonical goal stream.
//!
//! Coverage is a Lead decision. Satisfaction is derived from current observed
//! checks and accepted Works; neither a mapping nor source excerpts prove it.

mod checker;
mod model;
mod mutation;
mod successor;
mod view;
mod work;

use crate::{config::Loaded, evidence::hash};
use model::*;
use serde_json::{json, Value};
use std::path::Path;

pub(crate) use checker::first_program as checker_program;
pub(crate) use checker::resolve as resolve_checker;
pub(crate) use model::CheckerInput;

pub(crate) use mutation::{assign, assign_prepared_start, cover, require};
pub(crate) use successor::{assign_successor, ensure_linked_for_retirement};
pub(crate) use view::{
    all_current, bounded_goal_route, cover_summary, original_native_scope_digest,
    projection_selected,
};
pub(crate) use work::{
    prepare, prepare_start, prepare_successor_replay, project_progress_for_work,
    write_scope_companion, ContractScope, PrepareRequest, Prepared,
};

pub(crate) use work::{checker_input, current_checker_evidence};

pub(crate) fn named(record: &Value) -> bool {
    record["continuation"]["kind"] == "goal_requirements"
}

/// Validate named recovery without importing evidence from another project.
pub(super) fn validate_named_record(record: &Value) -> Result<(), String> {
    Goal::read(record).map(|_| ())
}

pub(super) fn validate_named_owner(loaded: &Loaded, record: &Value) -> Result<(), String> {
    let goal = Goal::read(record)?;
    if effective_identity(loaded, record, &goal)? != identity(loaded)? {
        return Err("named goal belongs to another project".into());
    }
    Ok(())
}

/// The current recorded source snapshots, including the Goal's own source.
/// Historical requirement references remain in the journal, not this list.
pub(super) fn recorded_sources(record: &Value) -> Result<Vec<(String, String, String)>, String> {
    let goal = Goal::read(record)?;
    let mut sources = Vec::new();
    for item in
        std::iter::once(&goal.source).chain(goal.requirements.iter().map(|item| &item.source))
    {
        let source = (
            item.reference.clone(),
            item.sha256.clone(),
            item.text.clone(),
        );
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    Ok(sources)
}

fn effective_identity(loaded: &Loaded, record: &Value, goal: &Goal) -> Result<String, String> {
    super::owner_correction::effective_identity(loaded, record, &goal.project_identity)
}

pub(crate) fn bound(record: &Value, work: &str) -> bool {
    named(record)
        && record["continuation"]["mappings"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["work"] == work))
}

pub(crate) fn unresolved(record: &Value) -> bool {
    let Ok(goal) = Goal::read(record) else {
        return true;
    };
    !goal.source.coverage_confirmed
        || goal.requirements.is_empty()
        || goal.requirements.iter().any(|requirement| {
            !goal
                .mappings
                .iter()
                .any(|mapping| mapping.active && mapping.requirement == requirement.reference())
        })
}

/// The named requirements no active Work mapping covers, each with the
/// source it was recorded from, read from the Goal record alone.
pub(crate) fn unmapped(record: &Value) -> Vec<(String, String)> {
    let Ok(goal) = Goal::read(record) else {
        return Vec::new();
    };
    goal.requirements
        .iter()
        .filter(|requirement| {
            !goal
                .mappings
                .iter()
                .any(|mapping| mapping.active && mapping.requirement == requirement.reference())
        })
        .map(|requirement| (requirement.id.clone(), requirement.source.reference.clone()))
        .collect()
}

pub(crate) fn identity(loaded: &Loaded) -> Result<String, String> {
    let root = loaded
        .product_root
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let root = root
        .to_str()
        .ok_or("project identity path is not valid UTF-8")?;
    Ok(hash::value(&json!({"root":root,"id":loaded.project_id})))
}

/// Read a requirement source or project checker (`label`) the Lead names; an
/// outside path is refused by the one root helper with its route.
fn source(loaded: &Loaded, label: &str, path: &str) -> Result<Source, String> {
    use crate::project::path::SecureBytesResult;
    let path = crate::project::path::inputs::confined(&loaded.product_root, label, path)?;
    let path = path.as_str();
    let bytes =
        match crate::project::path::secure_bytes_observation(&loaded.product_root, path, label) {
            SecureBytesResult::Bytes(bytes) => bytes,
            _ => {
                return Err(format!(
                    "{label} must be a readable regular project file without symlinks: {path}"
                ))
            }
        };
    if bytes.is_empty() || bytes.len() > MAX_SOURCE {
        return Err("requirement source must contain 1–32768 bytes".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "requirement source is not valid UTF-8")?;
    if text.contains('\0') {
        return Err("requirement source contains NUL".into());
    }
    Ok(Source {
        reference: path.into(),
        sha256: hash::text(&text),
        text,
        coverage_confirmed: false,
    })
}

fn selected(goal: &Goal, ids: &str) -> Result<Vec<RequirementRef>, String> {
    let mut result = Vec::new();
    for id in ids.split(',') {
        if result.iter().any(|item: &RequirementRef| item.id == id) {
            return Err("requirement selection contains a duplicate ID".into());
        }
        let requirement = goal
            .requirements
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| format!("requirement {id} is not in the agreed goal"))?;
        result.push(requirement.reference());
    }
    if result.is_empty() {
        return Err("select at least one agreed requirement".into());
    }
    Ok(result)
}

fn next_record(previous: &Value, goal_id: &str) -> Result<Value, String> {
    if previous["goalId"] != goal_id {
        return Err("canonical goal identity does not match".into());
    }
    let revision = previous["revision"]
        .as_u64()
        .ok_or("goal revision is missing")?;
    let mut record = previous.clone();
    record
        .as_object_mut()
        .ok_or("goal record malformed")?
        .remove("eventSha256");
    record["version"] = json!(4);
    record["revision"] = json!(revision.checked_add(1).ok_or("goal revision exhausted")?);
    record["predecessor"] = json!({"goalId":goal_id,"revision":revision});
    record["successorOf"] = Value::Null;
    record["closure"] = json!({"closed":false,"revision":null,"resultRefs":[]});
    Ok(record)
}

pub(crate) fn close(
    root: &Path,
    loaded: &Loaded,
    goal_id: &str,
    result_ref: &str,
) -> Result<Value, String> {
    super::mutate(root, loaded, |previous| {
        let previous = previous.ok_or("no canonical goal is open")?;
        validate_close_candidate(
            loaded,
            root,
            previous,
            goal_id,
            result_ref,
            all_current(loaded, previous)?,
        )?;
        if previous["closure"]["closed"] == true
            && previous["closure"]["resultRefs"] == json!([result_ref])
        {
            return Ok(previous.clone());
        }
        let mut record = next_record(previous, goal_id)?;
        record["closure"] = json!({"closed":true,"revision":record["revision"],"resultRefs":[result_ref],"owner":"lead"});
        Ok(super::sealed(record, Some(previous)))
    })
}

/// Currentness predicate shared by named-category closure and its status
/// projection. The projection must not suggest another integration when an
/// additional accepted category reference is the actual close blocker.
pub(crate) fn category_result_current(
    loaded: &Loaded,
    previous: &Value,
    reference: &str,
) -> Result<bool, String> {
    if super::owner_correction::uncredited_reference(loaded, previous, reference)? {
        return Ok(false);
    }
    let Some(evidence) = crate::run::result_ref_evidence(loaded, reference)? else {
        return Err("goal result is unavailable".into());
    };
    if !evidence.accepted || !evidence.artifact_current || evidence.drift.is_some() {
        return Ok(false);
    }
    if evidence.inputs_current == Some(true) {
        return Ok(true);
    }
    super::journey::result_ref_current_or_supported(
        loaded,
        previous,
        reference,
        evidence.inputs_current,
    )
}

/// The exact read-only predicates used both by `goal close` and its offered
/// readiness route. A displayed close route is therefore executable now.
pub(crate) fn validate_close_candidate(
    loaded: &Loaded,
    root: &Path,
    previous: &Value,
    goal_id: &str,
    result_ref: &str,
    coverage_current: bool,
) -> Result<(), String> {
    let goal = Goal::read(previous)?;
    if previous["goalId"] != goal_id {
        return Err("canonical goal identity does not match".into());
    }
    super::journey::require_close_ready(loaded, root, previous)?;
    super::journey::require_owner_corrected_integration(loaded, previous, result_ref)?;
    if !coverage_current {
        return Err("required goal coverage is missing, failed, stale or unknown".into());
    }
    let contract = work::contract(loaded, result_ref)?;
    if !work::scope_matches_root(loaded, result_ref, root)? {
        return Err(
            "integration Work's frozen named contract selects a different Goal journal".into(),
        );
    }
    if !contract.integration
        || contract.goal_id != goal_id
        || contract.project_identity != identity(loaded)?
        || goal
            .requirements
            .iter()
            .any(|requirement| !contract.covers(&requirement.reference()))
    {
        return Err(
            "closure needs a checked integration Work covering every current requirement revision"
                .into(),
        );
    }
    if work::evidence(loaded, result_ref, &contract)?["state"] != "current" {
        return Err(
            "integration Work lacks current observed checks, required review or Lead acceptance"
                .into(),
        );
    }
    if super::CATEGORIES
        .iter()
        .any(|category| !super::category_resolved(previous, category))
    {
        return Err("additional goal obligations or decisions remain unresolved".into());
    }
    for category in super::CATEGORIES {
        for item in previous[category]
            .as_array()
            .ok_or("goal category malformed")?
        {
            for reference in item["resultRefs"]
                .as_array()
                .ok_or("goal result references malformed")?
            {
                let reference = reference
                    .as_str()
                    .ok_or("goal result reference malformed")?;
                let current =
                    category_result_current(loaded, previous, reference).map_err(|_| {
                        format!("additional goal result in {category} is stale or unknown")
                    })?;
                if !current {
                    return Err(format!(
                        "additional goal result in {category} is stale or unknown"
                    ));
                }
            }
            if item["disposition"] == "direct" {
                let evidence = super::direct_completion_inputs(loaded, previous, item)
                    .map_err(|_| "additional direct completion is stale or unknown")?;
                if !evidence.is_some_and(|(a, b)| a == b) {
                    return Err("additional direct completion is stale or unknown".into());
                }
            }
        }
    }
    Ok(())
}
