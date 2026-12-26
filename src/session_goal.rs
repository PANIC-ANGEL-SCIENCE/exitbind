// Owns canonical Lead session-Goal state and journal reads.
// Refuses inconsistent recovery snapshots; see `src/main.rs`.
//! Canonical, Lead-owned evolving session goal state.
//!

use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

pub(crate) mod adoption;
pub(crate) mod association;
mod closure;
mod continuity;
pub(crate) mod display;
pub(crate) mod goal_summary;
mod journal_form;
mod mutation;
use mutation::mutate_associated;
pub(crate) use mutation::{mutate, mutate_history, sealed, with_history};
pub(crate) mod journey;
pub(crate) mod native;
pub(crate) mod owner_correction;
pub(crate) mod quarantine;
pub(crate) mod recovery;
#[cfg(test)]
pub(crate) mod recovery_diagnostic;
pub(crate) mod requirements;
use closure::{category_resolved, direct_completion_inputs, unresolved};
pub(crate) use closure::{
    close, close_direct, direct_complete, validate_direct_candidate, validate_governed_candidate,
    DirectCompletionRequest,
};
mod current;
mod presentation;
mod progress;
pub(crate) use presentation::{
    context_summary, presentation, presentation_and_requirements_for_selected,
    presentation_for_loaded, presentation_for_selected, progress_detail_for_work,
    progress_for_loaded, progress_for_work, project_goal_progress_for_work, record_for_work,
    selected_observation_still_current, terminal_for_work, WorkGoalObservation,
};
pub(crate) mod usage;
pub(crate) use continuity::{
    advance_child_delivery, blocking_child, child_callback_scope, child_context, claim_child,
    claimed_child_context, continuation_bind, continuation_child, continuation_record,
    continuation_section, continuation_view, continuation_view_for_work, finalize_child,
    has_presented_child, latest_raw_result, note_child_delivery, prepare_child, raw_child_result,
    raw_child_results, recover_child, same_host_child_route, PermitTransition, PrepareFence,
};

const FILE: &str = "session-goal.jsonl";
const CATEGORIES: [&str; 5] = [
    "obligations",
    "findings",
    "blockers",
    "decisions",
    "externalActions",
];

fn relative() -> String {
    format!(
        "{}/{}",
        crate::project::layout_types::state_namespace(),
        FILE
    )
}

/// A Goal observation can encounter the same retained history through more
/// than one owner. Keep its failures on the request's existing budget so a
/// caller that omits optional journey details cannot present them as current.
fn with_history_observation<T>(
    operation: impl FnOnce(&mut Option<crate::run::inputs::ResumeInputBudget>) -> Result<T, String>,
) -> Result<T, String> {
    let mut budget = crate::run::inputs::active_resume_budget();
    let result = check_history_observation(&mut budget)
        .and_then(|()| operation(&mut budget))
        .and_then(|value| {
            check_history_observation(&mut budget)?;
            Ok(value)
        });
    if result.is_err() {
        if let Some(budget) = budget.as_mut() {
            if budget.limited_reason().is_none() {
                budget.mark_limited("goal_history_unavailable");
            }
        }
    }
    result
}

fn check_history_observation(
    budget: &mut Option<crate::run::inputs::ResumeInputBudget>,
) -> Result<(), String> {
    if let Some(budget) = budget {
        budget.check().map_err(str::to_owned)?;
    }
    Ok(())
}

fn observed_history_limit(
    budget: &mut Option<crate::run::inputs::ResumeInputBudget>,
    reason: &'static str,
    message: &'static str,
) -> Result<(), String> {
    if let Some(budget) = budget {
        budget.mark_limited(reason);
        return Err(message.into());
    }
    Ok(())
}

fn raw_history(root: &Path) -> Result<Option<String>, String> {
    with_history_observation(|budget| {
        let observed = if budget.is_some() {
            crate::project::path::secure_bytes_observation_bounded(
                root,
                &relative(),
                "session goal",
                RECOVERY_MAX_BYTES,
            )
        } else {
            crate::project::path::secure_bytes_observation(root, &relative(), "session goal")
        };
        let result = match observed {
            crate::project::path::SecureBytesResult::Bytes(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| "session goal is not valid UTF-8".into()),
            crate::project::path::SecureBytesResult::Absent(_) => {
                let legacy = root.join(format!(
                    "{}/session-goal.json",
                    crate::project::layout_types::state_namespace()
                ));
                match std::fs::symlink_metadata(legacy) {
                    Ok(_) => Err("legacy session goal format is unbound and unsupported".into()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(error) => Err(error.to_string()),
                }
            }
            crate::project::path::SecureBytesResult::Unsafe(error)
            | crate::project::path::SecureBytesResult::Unreadable(error) => Err(error),
            #[cfg(not(unix))]
            crate::project::path::SecureBytesResult::Unsupported(error) => Err(error),
        }?;
        check_history_observation(budget)?;
        if budget.is_some() {
            let raw = result.as_deref().unwrap_or_default();
            let mut physical = 0usize;
            for chunk in raw.as_bytes().chunks(16 * 1024) {
                check_history_observation(budget)?;
                physical += chunk.iter().filter(|byte| **byte == b'\n').count();
                if physical > RECOVERY_MAX_EVENTS {
                    observed_history_limit(
                        budget,
                        "goal_history_record_limit_exceeded",
                        "session goal observation exceeds 4096 physical records",
                    )?;
                }
            }
            if !raw.is_empty() && !raw.ends_with('\n') {
                physical += 1;
            }
            if physical > RECOVERY_MAX_EVENTS {
                observed_history_limit(
                    budget,
                    "goal_history_record_limit_exceeded",
                    "session goal observation exceeds 4096 physical records",
                )?;
            }
        }
        Ok(result)
    })
}

fn records(root: &Path) -> Result<Vec<Value>, String> {
    let raw = raw_history(root)?;
    records_from_raw(raw.as_deref())
}

#[cfg(test)]
pub(crate) fn compare_test_journey(
    loaded: &crate::config::Loaded,
    record: &Value,
    work: &str,
) -> Result<(Option<Value>, Option<Value>, bool), String> {
    let fresh = journey::progress_for_record(Some(loaded), record);
    let observed = journey::observe_work(loaded, record, work, false)?;
    let value = observed.value();
    let used_fresh = observed.used_fresh();
    observed.finish(loaded)?;
    Ok((fresh, value, used_fresh))
}

#[cfg(test)]
pub(crate) fn compare_test_close_routes(
    loaded: &crate::config::Loaded,
    observed_record: &Value,
    route_record: &Value,
    work: &str,
    root: &Path,
) -> Result<(Option<Value>, Option<Value>, bool), String> {
    progress::compare_close_routes(loaded, observed_record, route_record, work, root)
}

#[cfg(test)]
pub(crate) fn test_close_route_change(
    loaded: &crate::config::Loaded,
    record: &Value,
    work: &str,
    root: &Path,
    change: impl FnOnce(),
) -> Result<(), String> {
    progress::finish_after_close_route_change(loaded, record, work, root, change)
}

fn records_from_raw(raw: Option<&str>) -> Result<Vec<Value>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    with_history_observation(|budget| {
        if budget.is_some() && raw.len() as u64 > RECOVERY_MAX_BYTES {
            observed_history_limit(
                budget,
                "goal_history_byte_limit_exceeded",
                "session goal observation exceeds its byte bound",
            )?;
        }
        let mut lines = if budget.is_some() {
            raw.split('\n')
                .take(RECOVERY_MAX_EVENTS + 2)
                .collect::<Vec<_>>()
        } else {
            raw.split('\n').collect::<Vec<_>>()
        };
        if lines.last() == Some(&"") {
            lines.pop();
        }
        if budget.is_some() && lines.len() > RECOVERY_MAX_EVENTS {
            observed_history_limit(
                budget,
                "goal_history_record_limit_exceeded",
                "session goal observation exceeds 4096 physical records",
            )?;
        }
        let mut parsed = Vec::with_capacity(lines.len());
        for (index, line) in lines.iter().enumerate() {
            check_history_observation(budget)?;
            if line.trim().is_empty() {
                return Err(format!(
                    "invalid canonical session goal line {}: empty line",
                    index + 1
                ));
            }
            let value: Value = serde_json::from_str(line).map_err(|error| {
                format!("invalid canonical session goal line {}: {error}", index + 1)
            })?;
            let value = journal_form::resolve(value, parsed.last(), index + 1)?;
            check_history_observation(budget)?;
            validate_record(&value, parsed.last(), index + 1)?;
            check_history_observation(budget)?;
            parsed.push(value);
        }
        Ok(parsed)
    })
}

pub(crate) fn read(root: &Path) -> Result<Option<Value>, String> {
    Ok(records(root)?.pop())
}

/// Bounded, read-only Goal metadata acquisition for host continuation hooks.
/// This validates the complete retained hash chain but deliberately does not
/// reduce currentness, usage, evidence, or acceptance. It checks a cooperative
/// time budget while validating; byte and record limits separately cap input.
/// Exhausting the budget refuses recovery without returning partial metadata.
#[allow(dead_code)] // Retained for bounded Goal-only recovery readers and tests.
pub(crate) fn read_for_recovery(root: &Path) -> Result<Option<Value>, String> {
    Ok(recovery_fold(root, Instant::now(), &mut RecoveryNoop, false)?.latest)
}

const RECOVERY_MAX_BYTES: u64 = 64 * 1024 * 1024;
const RECOVERY_MAX_EVENTS: usize = 4096;
const RECOVERY_BUDGET: Duration = Duration::from_millis(750);

trait RecoveryObserver {
    fn physical(&mut self, _physical: &Value) -> Result<(), String> {
        Ok(())
    }
    fn logical(&mut self, _record: &Value, _previous: Option<&Value>) -> Result<(), String> {
        Ok(())
    }
}

struct RecoveryNoop;
impl RecoveryObserver for RecoveryNoop {}

struct RecoveryFold {
    latest: Option<Value>,
    fingerprint: Option<(usize, String)>,
}

fn recovery_time(started: Instant) -> Result<(), String> {
    if started.elapsed() > RECOVERY_BUDGET {
        return Err("native recovery Goal read exceeded its 750 ms cooperative budget".into());
    }
    Ok(())
}

fn recovery_time_at(started: Instant, _checkpoint: &'static str) -> Result<(), String> {
    let result = recovery_time(started);
    #[cfg(test)]
    if result.is_err() {
        recovery_diagnostic::budget_refusal(_checkpoint);
    }
    result
}

fn recovery_bytes(root: &Path) -> Result<Option<Vec<u8>>, String> {
    let relative = relative();
    match crate::project::path::secure_bytes_observation_bounded(
        root,
        &relative,
        "native recovery Goal journal",
        RECOVERY_MAX_BYTES,
    ) {
        crate::project::path::SecureBytesResult::Bytes(bytes) => Ok(Some(bytes)),
        crate::project::path::SecureBytesResult::Absent(_) => {
            let legacy = root.join(format!(
                "{}/session-goal.json",
                crate::project::layout_types::state_namespace()
            ));
            match std::fs::symlink_metadata(legacy) {
                Ok(_) => Err("legacy session goal format is unbound and unsupported".into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(format!("native recovery Goal lookup failed: {error}")),
            }
        }
        crate::project::path::SecureBytesResult::Unsafe(error)
        | crate::project::path::SecureBytesResult::Unreadable(error) => {
            Err(format!("native recovery Goal lookup failed: {error}"))
        }
        #[cfg(not(unix))]
        crate::project::path::SecureBytesResult::Unsupported(error) => {
            Err(format!("native recovery Goal lookup unsupported: {error}"))
        }
    }
}

fn recovery_recheck(
    root: &Path,
    started: Instant,
    expected: &Option<(usize, String)>,
) -> Result<(), String> {
    recovery_time_at(started, "beforeRecheckAcquire")?;
    #[cfg(test)]
    let acquire = recovery_diagnostic::timer(recovery_diagnostic::Phase::RecheckAcquire);
    let bytes = recovery_bytes(root)?;
    #[cfg(test)]
    drop(acquire);
    recovery_time_at(started, "afterRecheckAcquire")?;
    #[cfg(test)]
    let digest = recovery_diagnostic::timer(recovery_diagnostic::Phase::RecheckRawDigest);
    let observed = bytes
        .as_ref()
        .map(|data| (data.len(), crate::evidence::hash::bytes(data)));
    #[cfg(test)]
    drop(digest);
    recovery_time_at(started, "afterRecheckRawDigest")?;
    #[cfg(test)]
    let _compare = recovery_diagnostic::timer(recovery_diagnostic::Phase::RecheckCompare);
    if &observed != expected {
        return Err("native Goal owner and journal snapshot is inconsistent; retry".into());
    }
    Ok(())
}

fn recovery_fold(
    root: &Path,
    started: Instant,
    observer: &mut impl RecoveryObserver,
    fingerprint: bool,
) -> Result<RecoveryFold, String> {
    #[cfg(test)]
    let acquire_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::Acquire);
    let bytes = recovery_bytes(root)?;
    #[cfg(test)]
    drop(acquire_timer);
    recovery_time_at(started, "afterFirstAcquire")?;
    let Some(bytes) = bytes else {
        return Ok(RecoveryFold {
            latest: None,
            fingerprint: None,
        });
    };
    #[cfg(test)]
    recovery_diagnostic::input_bytes(bytes.len());
    let digest = fingerprint.then(|| {
        #[cfg(test)]
        let _timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::FirstRawDigest);
        (bytes.len(), crate::evidence::hash::bytes(&bytes))
    });
    recovery_time_at(started, "afterFirstRawDigest")?;
    #[cfg(test)]
    let _record_fold = recovery_diagnostic::timer(recovery_diagnostic::Phase::RecordFold);
    let raw = std::str::from_utf8(&bytes)
        .map_err(|_| "native recovery Goal journal is not valid UTF-8")?;
    #[cfg(test)]
    let newline_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::Newlines);
    // Count physical records before allocating per-line storage. Blank lines
    // are corruption (including interior blank lines); one final newline is
    // merely the normal ledger terminator.
    if raw.is_empty() {
        return Err("invalid canonical session goal journal: empty physical record".into());
    }
    let newline_count = raw.as_bytes().iter().filter(|byte| **byte == b'\n').count();
    let physical = newline_count + usize::from(!raw.ends_with('\n'));
    #[cfg(test)]
    {
        drop(newline_timer);
        recovery_diagnostic::newline_counts(newline_count, physical);
    }
    if physical > RECOVERY_MAX_EVENTS {
        return Err("native recovery Goal journal exceeds 4096 physical records; use the exact Goal read route".into());
    }
    let mut previous: Option<Value> = None;
    let mut count = 0usize;
    for (index, line) in raw.split_terminator('\n').enumerate() {
        if started.elapsed() > RECOVERY_BUDGET {
            #[cfg(test)]
            recovery_diagnostic::budget_refusal("beforeRecord");
            return Err("native recovery Goal read exceeded its 750 ms cooperative budget".into());
        }
        if line.trim().is_empty() {
            return Err(format!(
                "invalid canonical session goal line {}: empty physical record",
                index + 1
            ));
        }
        count += 1;
        if count > RECOVERY_MAX_EVENTS {
            return Err("native recovery Goal journal exceeds 4096 physical records; use the exact Goal read route".into());
        }
        #[cfg(test)]
        recovery_diagnostic::attempt(line.len());
        #[cfg(test)]
        let parse_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::ParseResolve);
        let value: Value = serde_json::from_str(line).map_err(|error| {
            format!("invalid canonical session goal line {}: {error}", index + 1)
        })?;
        observer.physical(&value)?;
        let value = journal_form::resolve(value, previous.as_ref(), index + 1)?;
        #[cfg(test)]
        drop(parse_timer);
        #[cfg(test)]
        let validate_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::Validate);
        validate_record(&value, previous.as_ref(), index + 1)?;
        observer.logical(&value, previous.as_ref())?;
        #[cfg(test)]
        {
            drop(validate_timer);
            recovery_diagnostic::completed();
        }
        previous = Some(value);
        if started.elapsed() > RECOVERY_BUDGET {
            #[cfg(test)]
            recovery_diagnostic::budget_refusal("afterValidation");
            return Err("native recovery Goal read exceeded its 750 ms cooperative budget".into());
        }
    }
    if raw.ends_with("\n\n") {
        return Err(
            "invalid canonical session goal journal: trailing blank physical record".into(),
        );
    }
    if started.elapsed() > RECOVERY_BUDGET {
        #[cfg(test)]
        recovery_diagnostic::budget_refusal("final");
        return Err("native recovery Goal read exceeded its 750 ms cooperative budget".into());
    }
    Ok(RecoveryFold {
        latest: previous,
        fingerprint: digest,
    })
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_record(value: &Value, previous: Option<&Value>, line: usize) -> Result<(), String> {
    #[cfg(test)]
    let header_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::SemanticLink);
    let object = value.as_object().ok_or_else(|| {
        format!("invalid canonical session goal line {line}: record is not an object")
    })?;
    let hash = object
        .get("eventSha256")
        .and_then(Value::as_str)
        .filter(|hash| valid_hash(hash))
        .ok_or_else(|| {
            format!("invalid canonical session goal line {line}: missing or invalid event hash")
        })?;
    #[cfg(test)]
    drop(header_timer);
    #[cfg(test)]
    let clone_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::CloneRemove);
    let mut without_hash = value.clone();
    without_hash
        .as_object_mut()
        .expect("validated object")
        .remove("eventSha256");
    #[cfg(test)]
    drop(clone_timer);
    #[cfg(test)]
    let hash_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::HashValue);
    if crate::evidence::hash::value(&without_hash) != hash {
        return Err(format!(
            "invalid canonical session goal line {line}: event hash mismatch"
        ));
    }
    #[cfg(test)]
    drop(hash_timer);
    #[cfg(test)]
    let semantic_timer = recovery_diagnostic::timer(recovery_diagnostic::Phase::SemanticLink);
    association::validate_record(value, line)?;
    journey::validate_record(value, line)?;
    recovery::validate_record(value, previous, line)?;
    quarantine::validate_record(value, line)?;
    adoption::validate_record(value, line)?;
    owner_correction::validate_transition(value, previous, line)?;
    let expected_previous_hash = previous
        .map(|record| record["eventSha256"].clone())
        .unwrap_or(Value::Null);
    if object.get("previousEventSha256") != Some(&expected_previous_hash) {
        return Err(format!(
            "invalid canonical session goal line {line}: predecessor hash mismatch"
        ));
    }
    let revision = object
        .get("revision")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            format!("invalid canonical session goal line {line}: revision is missing")
        })?;
    let goal_id = object
        .get("goalId")
        .and_then(Value::as_str)
        .filter(|goal_id| !goal_id.trim().is_empty())
        .ok_or_else(|| {
            format!("invalid canonical session goal line {line}: goal identity is missing")
        })?;
    if let Some(previous) = previous {
        let prior_revision = previous["revision"].as_u64().ok_or_else(|| {
            format!(
                "invalid canonical session goal line {}: prior revision is missing",
                line - 1
            )
        })?;
        if revision != prior_revision.saturating_add(1) {
            return Err(format!(
                "invalid canonical session goal line {line}: revision is not continuous"
            ));
        }
        let expected_predecessor = json!({
            "goalId": previous["goalId"],
            "revision": prior_revision,
        });
        if object.get("predecessor") != Some(&expected_predecessor) {
            return Err(format!(
                "invalid canonical session goal line {line}: predecessor linkage mismatch"
            ));
        }
        let expected_successor = if previous["goalId"].as_str() != Some(goal_id) {
            json!({"goalId": previous["goalId"], "revision": prior_revision})
        } else {
            Value::Null
        };
        if object.get("successorOf") != Some(&expected_successor) {
            return Err(format!(
                "invalid canonical session goal line {line}: successor linkage mismatch"
            ));
        }
    } else if revision != 1
        || object.get("predecessor") != Some(&Value::Null)
        || object.get("successorOf") != Some(&Value::Null)
    {
        return Err(format!(
            "invalid canonical session goal line {line}: initial linkage is invalid"
        ));
    }
    #[cfg(test)]
    drop(semantic_timer);
    Ok(())
}

fn history_ledger(root: &Path) -> Result<crate::run::ledger::LedgerPath, String> {
    crate::run::ledger::ledger_path(root, &relative(), true)
}

fn text(value: Option<&str>, name: &str) -> Result<String, String> {
    let value = value.unwrap_or("").trim();
    if value.is_empty() {
        return Err(format!("session goal requires --{name}"));
    }
    Ok(value.to_owned())
}

fn items(previous: Option<&Value>, key: &str) -> Vec<Value> {
    previous
        .and_then(|value| value[key].as_array())
        .cloned()
        .unwrap_or_default()
}

fn category_set(value: Option<&str>, name: &str) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let values = value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    for category in &values {
        if !CATEGORIES.contains(&category.as_str()) {
            return Err(format!("unknown session-goal category '{category}'"));
        }
    }
    if values.is_empty() {
        return Err(format!("session goal requires --{name}"));
    }
    Ok(values)
}

fn result_refs(value: Option<&str>) -> Result<Vec<Value>, String> {
    match value {
        Some(value) => Ok(vec![json!(text(Some(value), "result-ref")?)]),
        None => Ok(Vec::new()),
    }
}

fn current_inputs(loaded: &crate::config::Loaded) -> Result<String, String> {
    crate::run::inputs::fingerprint(loaded)
}

fn direct_item(
    list: &mut Vec<Value>,
    id: String,
    text_value: String,
    goal_id: &str,
    revision: u64,
    inputs_sha256: &str,
    category: &str,
) -> Result<(), String> {
    if let Some(existing) = list.iter().find(|item| item["id"] == id) {
        if !matches!(
            existing["disposition"].as_str(),
            Some("open") | Some("direct")
        ) {
            return Err(format!(
                "cannot replace governed completion in {category} with direct completion"
            ));
        }
    }
    let item = json!({
        "id": id,
        "text": text_value,
        "disposition": "direct",
        "resultRefs": [],
        "directCompletion": {
            "kind": "lead_reported",
            "goalId": goal_id,
            "revision": revision,
            "inputsSha256": inputs_sha256,
        },
    });
    if let Some(existing) = list.iter_mut().find(|item| item["id"] == id) {
        *existing = item;
    } else {
        list.push(item);
    }
    Ok(())
}

fn direct_external_item(
    list: &mut Vec<Value>,
    action: String,
    scope: &str,
    goal_id: &str,
    revision: u64,
    inputs_sha256: &str,
) -> Result<(), String> {
    if !matches!(scope, "in_scope" | "outside_scope") {
        return Err("--scope must be in_scope or outside_scope".into());
    }
    if let Some(existing) = list.iter().find(|item| item["id"] == action) {
        if !matches!(
            existing["disposition"].as_str(),
            Some("open") | Some("direct")
        ) {
            return Err(
                "cannot replace governed completion in external actions with direct completion"
                    .into(),
            );
        }
    }
    let item = json!({
        "id": action,
        "action": action,
        "scope": scope,
        "disposition": "direct",
        "resultRefs": [],
        "directCompletion": {
            "kind": "lead_reported",
            "goalId": goal_id,
            "revision": revision,
            "inputsSha256": inputs_sha256,
        },
    });
    if let Some(existing) = list.iter_mut().find(|item| item["id"] == action) {
        *existing = item;
    } else {
        list.push(item);
    }
    Ok(())
}

fn update_item(
    list: &mut Vec<Value>,
    id: String,
    text_value: String,
    disposition: Option<&str>,
    refs: Vec<Value>,
    category: &str,
) -> Result<(), String> {
    let disposition = disposition.unwrap_or("open");
    if !matches!(
        disposition,
        "open" | "accepted" | "outside_scope" | "successor"
    ) {
        return Err(format!("invalid disposition for {category}"));
    }
    if disposition != "open" && refs.is_empty() {
        return Err(format!("resolved {category} requires --result-ref"));
    }
    let item = json!({
        "id": id,
        "text": text_value,
        "disposition": disposition,
        "resultRefs": refs,
    });
    if let Some(existing) = list.iter_mut().find(|item| item["id"] == id) {
        *existing = item;
    } else {
        list.push(item);
    }
    Ok(())
}

fn external_item(
    list: &mut Vec<Value>,
    action: String,
    scope: &str,
    disposition: Option<&str>,
    refs: Vec<Value>,
) -> Result<(), String> {
    if !matches!(scope, "in_scope" | "outside_scope") {
        return Err("--scope must be in_scope or outside_scope".into());
    }
    let disposition = disposition.unwrap_or(if scope == "outside_scope" {
        "outside_scope"
    } else {
        "open"
    });
    if !matches!(
        disposition,
        "open" | "accepted" | "outside_scope" | "successor"
    ) {
        return Err("invalid external-action disposition".into());
    }
    if disposition != "open" && refs.is_empty() {
        return Err("resolved external action requires --result-ref".into());
    }
    let item = json!({
        "id": action,
        "action": action,
        "scope": scope,
        "disposition": disposition,
        "resultRefs": refs,
    });
    if let Some(existing) = list.iter_mut().find(|item| item["id"] == action) {
        *existing = item;
    } else {
        list.push(item);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn incorporate(
    root: &Path,
    loaded: &crate::config::Loaded,
    goal_id: &str,
    goal: &str,
    obligation: Option<&str>,
    finding: Option<&str>,
    blocker: Option<&str>,
    decision: Option<&str>,
    external_action: Option<&str>,
    external_scope: Option<&str>,
    disposition: Option<&str>,
    result_ref: Option<&str>,
    considered: Option<&str>,
    none_applicable: Option<&str>,
    native_session: bool,
) -> Result<Value, String> {
    incorporate_with_expected_event(
        root,
        loaded,
        goal_id,
        goal,
        obligation,
        finding,
        blocker,
        decision,
        external_action,
        external_scope,
        disposition,
        result_ref,
        considered,
        none_applicable,
        native_session,
        None,
    )
}

/// Optionally bind a decision resolution to the exact current open Goal event.
/// The comparison and append share the canonical journal lock.
#[allow(clippy::too_many_arguments)]
pub(crate) fn incorporate_with_expected_event(
    root: &Path,
    loaded: &crate::config::Loaded,
    goal_id: &str,
    goal: &str,
    obligation: Option<&str>,
    finding: Option<&str>,
    blocker: Option<&str>,
    decision: Option<&str>,
    external_action: Option<&str>,
    external_scope: Option<&str>,
    disposition: Option<&str>,
    result_ref: Option<&str>,
    considered: Option<&str>,
    none_applicable: Option<&str>,
    native_session: bool,
    expected_event_sha256: Option<&str>,
) -> Result<Value, String> {
    let goal_id = text(Some(goal_id), "goal-id")?;
    let goal = text(Some(goal), "goal")?;
    let considered = category_set(considered, "consider")?;
    let none_applicable = category_set(none_applicable, "none-applicable")?;
    if considered
        .iter()
        .any(|category| none_applicable.contains(category))
    {
        return Err("a category cannot be both considered and none-applicable".into());
    }
    let refs = result_refs(result_ref)?;
    let guarded_decision = if let Some(expected) = expected_event_sha256 {
        if !valid_hash(expected) {
            return Err("--expected-event-sha256 must be a SHA-256 hash".into());
        }
        if disposition != Some("accepted")
            || refs.is_empty()
            || obligation.is_some()
            || finding.is_some()
            || blocker.is_some()
            || external_action.is_some()
            || external_scope.is_some()
            || !considered.is_empty()
            || !none_applicable.is_empty()
        {
            return Err(
                "--expected-event-sha256 requires one accepted decision and --result-ref".into(),
            );
        }
        Some(text(decision, "decision")?)
    } else {
        None
    };
    mutate(root, loaded, |previous| {
        if let (Some(expected), Some(question)) =
            (expected_event_sha256, guarded_decision.as_deref())
        {
            let current = previous.ok_or("expected Goal event is unavailable")?;
            if current["eventSha256"].as_str() != Some(expected)
                || current["goalId"].as_str() != Some(goal_id.as_str())
                || current["goal"].as_str() != Some(goal.as_str())
                || current["closure"]["closed"].as_bool() != Some(false)
                || !items(Some(current), "decisions").iter().any(|item| {
                    item["id"].as_str() == Some(question)
                        && item["text"].as_str() == Some(question)
                        && item["disposition"].as_str() == Some("open")
                })
            {
                return Err("expected open Goal decision is no longer current".into());
            }
        }
        let revision = previous
            .and_then(|value| value["revision"].as_u64())
            .unwrap_or(0)
            .saturating_add(1);
        let mut obligations = items(previous, "obligations");
        let mut findings = items(previous, "findings");
        let mut blockers = items(previous, "blockers");
        let mut decisions = items(previous, "decisions");
        let mut external_actions = items(previous, "externalActions");
        let supplied = [
            ("obligations", obligation.is_some()),
            ("findings", finding.is_some()),
            ("blockers", blocker.is_some()),
            ("decisions", decision.is_some()),
            ("externalActions", external_action.is_some()),
        ];
        if let Some(value) = obligation {
            let value = text(Some(value), "obligation")?;
            update_item(
                &mut obligations,
                value.clone(),
                value,
                disposition,
                refs.clone(),
                "obligations",
            )?;
        }
        if let Some(value) = finding {
            let value = text(Some(value), "finding")?;
            update_item(
                &mut findings,
                value.clone(),
                value,
                disposition,
                refs.clone(),
                "findings",
            )?;
        }
        if let Some(value) = blocker {
            let value = text(Some(value), "blocker")?;
            update_item(
                &mut blockers,
                value.clone(),
                value,
                disposition,
                refs.clone(),
                "blockers",
            )?;
        }
        if let Some(value) = decision {
            let value = text(Some(value), "decision")?;
            update_item(
                &mut decisions,
                value.clone(),
                value,
                disposition,
                refs.clone(),
                "decisions",
            )?;
        }
        if let Some(value) = external_action {
            external_item(
                &mut external_actions,
                text(Some(value), "external-action")?,
                external_scope.unwrap_or("in_scope"),
                disposition,
                refs,
            )?;
        }
        let mut category_state = previous
            .and_then(|value| value["categories"].as_object().cloned())
            .unwrap_or_default();
        for (category, present) in supplied {
            if present || considered.iter().any(|item| item == category) {
                category_state.insert(category.into(), json!("considered"));
            }
        }
        for category in &none_applicable {
            if supplied
                .iter()
                .any(|(name, present)| *name == category && *present)
            {
                return Err(format!(
                    "{category} has facts and cannot be none-applicable"
                ));
            }
            category_state.insert(category.clone(), json!("none_applicable"));
        }
        let predecessor =
            previous.map(|value| json!({"goalId": value["goalId"], "revision": value["revision"]}));
        let successor_of = previous
            .filter(|value| value["goalId"] != goal_id)
            .map(|value| json!({"goalId": value["goalId"], "revision": value["revision"]}));
        let mut next = json!({
            "kind": "lead_session_goal",
            "version": if previous.is_some_and(|record| record["goalId"] == goal_id && !record["continuation"].is_null()) { 3 } else { 2 },
            "goalId": goal_id,
            "revision": revision,
            "goal": goal,
            "source": {"owner": "lead", "kind": "explicit_incorporation"},
            "predecessor": predecessor,
            "successorOf": successor_of,
            "obligations": obligations,
            "findings": findings,
            "blockers": blockers,
            "decisions": decisions,
            "externalActions": external_actions,
            "categories": category_state,
            "closure": {"closed": false, "revision": Value::Null, "resultRefs": []},
            "continuation": previous.filter(|record| record["goalId"] == goal_id).map_or(Value::Null, |record| record["continuation"].clone()),
        });
        journey::transition(previous, &mut next, native_session)?;
        Ok(sealed(next, previous))
    })
}
