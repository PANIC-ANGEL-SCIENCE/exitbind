// Applies revisioned requirement intake and Work coverage mapping.
// Refuses commas in requirement IDs; see `src/session_goal/requirements.rs`.
//! Revisioned intake, explicit coverage and idempotent Work mapping.

use super::*;
use std::path::Path;

pub(crate) fn require(
    root: &Path,
    loaded: &Loaded,
    goal_id: &str,
    id: &str,
    text: &str,
    artifact: &str,
) -> Result<Value, String> {
    model::validate_text(id, 64)?;
    if id.contains(',') {
        return Err("requirement ID cannot contain a comma".into());
    }
    model::validate_text(text, 1024)?;
    let approved = source(loaded, "requirement source", artifact)?;
    if !approved.text.contains(text) {
        return Err("requirement must be an exact excerpt of the approved source file".into());
    }
    let project = identity(loaded)?;
    super::super::mutate(root, loaded, |previous| {
        if source(loaded, "requirement source", artifact)? != approved {
            return Err("requirement source no longer matches its selected bytes".into());
        }
        let previous =
            previous.ok_or("incorporate the agreed goal before adding named requirements")?;
        if previous["goalId"] != goal_id {
            return Err("canonical goal identity does not match".into());
        }
        let mut goal = if named(previous) {
            Goal::read(previous)?
        } else {
            if !previous["continuation"].is_null() {
                return Err("existing single-Work continuation must be preserved; use a distinct canonical goal".into());
            }
            Goal {
                kind: "goal_requirements".into(),
                version: 2,
                project_identity: project.clone(),
                source: approved.clone(),
                requirements: vec![],
                mappings: vec![],
            }
        };
        if effective_identity(loaded, previous, &goal)? != project {
            return Err("named goal belongs to another project".into());
        }
        if let Some(requirement) = goal.requirements.iter_mut().find(|item| item.id == id) {
            if requirement.text == text
                && requirement.source.sha256 == approved.sha256
                && super::super::owner_correction::current_source_path(
                    previous,
                    &requirement.source.reference,
                    &requirement.source.sha256,
                )? == approved.reference
            {
                return Ok(previous.clone());
            }
            if requirement.history.len() >= MAX_REQUIREMENTS {
                return Err("requirement correction history bound exceeded".into());
            }
            requirement.history.push(requirement.reference());
            requirement.revision = requirement
                .revision
                .checked_add(1)
                .ok_or("requirement revision exhausted")?;
            requirement.text = text.into();
            requirement.source = approved.clone();
        } else {
            if goal.requirements.len() >= MAX_REQUIREMENTS {
                return Err("named requirement bound exceeded".into());
            }
            goal.requirements.push(Requirement {
                id: id.into(),
                revision: 1,
                text: text.into(),
                source: approved.clone(),
                history: vec![],
            });
        }
        goal.source.coverage_confirmed = false;
        let mut record = next_record(previous, goal_id)?;
        record["categories"]["obligations"] = json!("considered");
        record["continuation"] = serde_json::to_value(goal).map_err(|e| e.to_string())?;
        Ok(super::super::sealed(record, Some(previous)))
    })
}

pub(crate) fn cover(root: &Path, loaded: &Loaded, goal_id: &str) -> Result<Value, String> {
    super::super::mutate(root, loaded, |previous| {
        let previous = previous.ok_or("no canonical goal is open")?;
        if previous["goalId"] != goal_id {
            return Err("canonical goal identity does not match".into());
        }
        let mut goal = Goal::read(previous)?;
        if effective_identity(loaded, previous, &goal)? != identity(loaded)? {
            return Err("named goal belongs to another project".into());
        }
        if goal.source.coverage_confirmed {
            return Ok(previous.clone());
        }
        goal.source.coverage_confirmed = true;
        let mut record = next_record(previous, goal_id)?;
        record["continuation"] = serde_json::to_value(goal).map_err(|e| e.to_string())?;
        Ok(super::super::sealed(record, Some(previous)))
    })
}

/// Add contributors, or explicitly replace the selected requirements' active
/// contributors. Retired mappings stay in history; requirements never shrink.
pub(crate) fn assign(
    root: &Path,
    loaded: &Loaded,
    goal_id: &str,
    ids: &str,
    work_id: &str,
    replace: bool,
) -> Result<Value, String> {
    assign_inner(root, loaded, goal_id, ids, work_id, replace, None)
}

/// Complete the named binding of a newly started Work only while the exact
/// selected event remains current. A partial start remains inspectable.
pub(crate) fn assign_prepared_start(
    root: &Path,
    loaded: &Loaded,
    prepared: &work::Prepared,
    work_id: &str,
    expected_event: &str,
) -> Result<Value, String> {
    assign_inner(
        root,
        loaded,
        &prepared.goal_id,
        &prepared.requirements,
        work_id,
        false,
        Some((prepared, expected_event)),
    )
}

fn assign_inner(
    root: &Path,
    loaded: &Loaded,
    goal_id: &str,
    ids: &str,
    work_id: &str,
    replace: bool,
    prepared_start: Option<(&work::Prepared, &str)>,
) -> Result<Value, String> {
    if prepared_start.is_none() && !work::scope_matches_root(loaded, work_id, root)? {
        return Err("Work's frozen named contract selects a different Goal journal".into());
    }
    let (contract, start_record) = work::parse_contract(loaded, work_id)?;
    let start = start_record["eventSha256"]
        .as_str()
        .ok_or("Work start identity is missing")?
        .to_owned();
    super::super::mutate(root, loaded, |previous| {
        let previous = previous.ok_or("no canonical goal is open")?;
        if prepared_start.is_some_and(|(_, event)| previous["eventSha256"].as_str() != Some(event))
        {
            return Err("prepared Goal changed before named Work mapping".into());
        }
        if super::super::owner_correction::uncredited_reference(loaded, previous, work_id)? {
            return Err("owner correction retained this Work without evidence credit".into());
        }
        if previous["goalId"] != goal_id || contract.goal_id != goal_id {
            return Err("Work belongs to a different goal".into());
        }
        let mut goal = Goal::read(previous)?;
        let project = effective_identity(loaded, previous, &goal)?;
        if project != identity(loaded)? || contract.project_identity != project {
            return Err("Work belongs to a different project".into());
        }
        let references = selected(&goal, ids)?;
        if references.iter().any(|item| !contract.covers(item)) {
            return Err(
                "Work did not freeze coverage of the exact requirement revision before execution"
                    .into(),
            );
        }
        let before = serde_json::to_value(&goal).map_err(|e| e.to_string())?;
        for reference in references {
            if replace {
                for mapping in &mut goal.mappings {
                    if mapping.requirement.id == reference.id
                        && (mapping.work != work_id || mapping.requirement != reference)
                    {
                        mapping.active = false;
                    }
                }
            }
            if let Some(mapping) = goal.mappings.iter_mut().find(|item| {
                item.work == work_id
                    && item.requirement == reference
                    && item.start_event_sha256 == start
            }) {
                mapping.active = true;
            } else {
                if goal.mappings.len() >= MAX_MAPPINGS {
                    return Err("declared Work mapping bound exceeded".into());
                }
                goal.mappings.push(Mapping {
                    work: work_id.into(),
                    requirement: reference,
                    start_event_sha256: start.clone(),
                    active: true,
                });
            }
        }
        let after = serde_json::to_value(goal).map_err(|e| e.to_string())?;
        if before == after {
            return Ok(previous.clone());
        }
        let mut record = next_record(previous, goal_id)?;
        record["continuation"] = after;
        if let Some((prepared, _)) = prepared_start {
            work::write_scope_companion(loaded, work_id, &start, prepared)?;
        }
        Ok(super::super::sealed(record, Some(previous)))
    })
}
