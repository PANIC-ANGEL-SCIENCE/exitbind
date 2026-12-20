// Projects agent-facing Work responses into bounded envelopes.
// Refuses continuation mutation responses over budget; see `src/work/mod.rs`.
//! Bounded default projection for agent-facing work responses.
//!
//! The full response remains the compatibility surface.  This view keeps the
//! decision and its stable identities, while making omitted detail reachable
//! through the existing `work expand` references.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

use super::response_recovery::recovery_command;
use crate::emitted::Route;
mod candidates;
mod log_tail;
mod next;
mod presentation;
use candidates::retain_small_candidates;
pub(crate) use next::compact_next;
use next::{assignment_summary, minimal_next, preserve_next_omission_markers};
use presentation::minimal_presentation;
pub(crate) use presentation::{compact_goal_progress, compact_presentation};

pub(crate) const MAX_RESPONSE_BYTES: usize = 8 * 1024;

/// Match the Work CLI's final decoration, JSON mode and trailing newline.
pub(crate) fn response_fits(value: &Value) -> Result<bool, String> {
    let rendered = super::effective_action::attach(value);
    crate::presentation::json_output::fits(&rendered, MAX_RESPONSE_BYTES)
}

pub(crate) fn minimal_current(current: &Value) -> Value {
    if !current.is_object() {
        return current.clone();
    }
    let mut value = current.clone();
    value["actionForm"] = json!({"version": current["actionForm"]["version"],
        "state": current["actionForm"]["state"], "binding": current["binding"],
        "leadChoiceRequired": current["actionForm"]["leadChoiceRequired"],
        "detail": "current.details.grouped", "requiresDetail": true});
    if value["repair"].is_object() {
        value["repair"].as_object_mut().unwrap().remove("reason");
    }
    value
}

/// Reuse the established semantic summaries when public route completion
/// leaves too little room for the ordinary compact envelope.
pub(crate) fn transport_semantics(value: &Value) -> Value {
    let mut result = Map::new();
    if let Some(current) = value.get("current").filter(|current| current.is_object()) {
        result.insert("current".into(), minimal_current(current));
    }
    if let Some(next) = value.get("next").filter(|next| next.is_object()) {
        result.insert("next".into(), minimal_next(next));
    }
    if let Some(help) = value
        .get("humanHelp")
        .filter(|help| help["preservationAssignment"].is_object())
    {
        result.insert("humanHelp".into(), minimal_human_help(help));
    }
    if let Some(presentation) = value
        .get("presentation")
        .filter(|presentation| presentation.is_object())
    {
        result.insert("presentation".into(), minimal_presentation(presentation));
    }
    Value::Object(result)
}

pub(crate) fn complete_transport_full_command(value: &mut Value, config: &std::path::Path) -> bool {
    let needs_executable = value["fullCommandSameExecutableRequired"] == true;
    let needs_config = value["fullCommandSameConfigRequired"] == true;
    if !needs_executable && !needs_config {
        return true;
    }
    let mut route = json!({"command":value["fullCommand"],
        "sameExecutableRequired":needs_executable,"sameConfigRequired":needs_config});
    let complete = crate::emitted::complete_known(&mut route, config);
    let Some(object) = value.as_object_mut() else {
        return false;
    };
    object.remove("fullCommandSameExecutableRequired");
    object.remove("fullCommandSameConfigRequired");
    if complete && route["command"].is_array() {
        object.insert("fullCommand".into(), route["command"].clone());
        true
    } else {
        object.remove("fullCommand");
        false
    }
}

pub(crate) fn semantic_partial(
    value: &Value,
    route: Value,
    continuation: Option<Value>,
) -> Result<Value, String> {
    let fits = |value: &Value| {
        serde_json::to_vec(value)
            .map(|bytes| bytes.len() < crate::work::compact::MAX_RESPONSE_BYTES)
            .map_err(|error| error.to_string())
    };
    let semantic = transport_semantics(value);
    let mut partial = json!({"compact":true,"complete":false,"status":value["status"],
        "work":value["work"],"reason":"compact facts or commands were summarized or omitted at the response bound",
        "recovery":route,"omitted":["other compact detail"]});
    if !fits(&partial)? {
        crate::emitted::omit_commands(&mut partial["recovery"]);
    }
    for key in [
        "current",
        "next",
        "pauseRecord",
        "selection",
        "history",
        "presentation",
        "effectiveAction",
        "discovery",
    ] {
        if let Some(candidate) = semantic.get(key).or_else(|| value.get(key)) {
            partial[key] = candidate.clone();
        }
    }
    if let Some(help) = semantic.get("humanHelp") {
        partial["humanHelp"] = help.clone();
    }
    if let Some(continuation) = continuation {
        partial["continuation"] = continuation;
    }
    for key in ["effectiveAction", "discovery", "history"] {
        if !fits(&partial)? && partial.as_object_mut().unwrap().remove(key).is_some() {
            partial["omitted"].as_array_mut().unwrap().push(json!(key));
        }
    }
    if !fits(&partial)? {
        if let Some(current) = partial.get_mut("current").and_then(Value::as_object_mut) {
            if current.remove("details").is_some() {
                if let Some(form) = current.get_mut("actionForm").and_then(Value::as_object_mut) {
                    form.remove("detail");
                }
                partial["omitted"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("current.details"));
            }
        }
    }
    if !fits(&partial)? && partial.get("continuation").is_some() {
        let mut without_recovery_command = partial.clone();
        crate::emitted::omit_commands(&mut without_recovery_command["recovery"]);
        if fits(&without_recovery_command)? {
            partial = without_recovery_command;
        }
    }
    if !fits(&partial)? && partial.get("pauseRecord").is_some() {
        let mut without_recovery_command = partial.clone();
        crate::emitted::omit_commands(&mut without_recovery_command["recovery"]);
        if fits(&without_recovery_command)? {
            partial = without_recovery_command;
        } else {
            if let Some(continuation) = without_recovery_command.get_mut("continuation") {
                crate::emitted::omit_commands(continuation);
            }
            if fits(&without_recovery_command)? {
                partial = without_recovery_command;
            } else {
                partial.as_object_mut().unwrap().remove("pauseRecord");
                partial["omitted"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("pauseRecord"));
            }
        }
    }
    for key in ["presentation", "current", "next", "selection", "humanHelp"] {
        if !fits(&partial)? && partial.as_object_mut().unwrap().remove(key).is_some() {
            partial["omitted"].as_array_mut().unwrap().push(json!(key));
        }
    }
    if !fits(&partial)? {
        crate::emitted::omit_commands(&mut partial["recovery"]);
    }
    if !fits(&partial)? && partial.get("continuation").is_some() {
        crate::emitted::omit_commands(&mut partial["continuation"]);
    }
    if !fits(&partial)?
        && partial
            .as_object_mut()
            .unwrap()
            .remove("continuation")
            .is_some()
    {
        partial["omitted"]
            .as_array_mut()
            .unwrap()
            .push(json!("continuation"));
    }
    if !fits(&partial)? {
        return Err("bounded compact recovery exceeds the output budget".into());
    }
    Ok(partial)
}

fn bounded_current_routes(current: &Value, config_path: &Path) -> Value {
    let mut value = minimal_current(current);
    if let Some(details) = value["details"].as_object_mut() {
        for route in details.values_mut() {
            rebudget_route(route, "command", config_path);
        }
    }
    for pointer in [
        "/completion/detail/command",
        "/completion/receipt/export/command",
    ] {
        if let Some(route) = value.pointer_mut(pointer) {
            rebudget_route(route, "argv", config_path);
        }
    }
    value
}

fn rebudget_route(route: &mut Value, argv_key: &str, config_path: &Path) {
    let Some(mut suffix) = route[argv_key].as_array().and_then(|argv| {
        argv.iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
    }) else {
        return;
    };
    if route["sameConfigRequired"] != true {
        if suffix.last().map(String::as_str) != config_path.to_str() {
            return;
        }
        suffix.pop();
    }
    if route["sameExecutableRequired"] != true && !suffix.is_empty() {
        suffix.remove(0);
    }
    if suffix.first().map(String::as_str) != Some("work") {
        return;
    }
    let Ok(printed) = Route::reprinted(suffix, config_path) else {
        return;
    };
    let command = printed.within(256);
    route[argv_key] = command.argv_value().clone();
    route["sameConfigRequired"] = json!(command.needs_config());
    route["sameExecutableRequired"] = json!(command.needs_executable());
}

/// A read route with its configuration, bounded for a compact response:
/// `{"command", "sameConfigRequired", "sameExecutableRequired"}`.
pub(crate) fn continuation_route(config_path: &Path, route: Route) -> Value {
    route
        .config(config_path)
        .within(CONTINUATION_ARGV_BYTES)
        .command_json()
}

pub(crate) const CONTINUATION_ARGV_BYTES: usize = 1024;

/// Use the existing read-only continuation owner when the inline view is too
/// large for a compact Work response; never truncate its contents or argv.
pub(crate) fn continuation_reference(continuation: &Value, work: &str, config: &Path) -> Value {
    let route = continuation_route(config, Route::new(["work", "continuation", work]));
    json!({"work":continuation["work"],"goalRevision":continuation["goalRevision"],
        "binding":continuation["binding"],"readOnly":continuation["readOnly"],"requiresExpansion":true,
        "command":route["command"],"sameConfigRequired":route["sameConfigRequired"],
        "sameExecutableRequired":route["sameExecutableRequired"]})
}

pub(crate) fn compact_continuation(
    continuation: &Value,
    work: &str,
    config: &Path,
) -> Result<Value, String> {
    if serialized_len(continuation)? <= 2_500 {
        Ok(continuation.clone())
    } else {
        Ok(continuation_reference(continuation, work, config))
    }
}

pub(crate) fn continuation_mutation(
    record: &Value,
    work: &str,
    action: &str,
    appended: bool,
    config_path: &Path,
) -> Result<Value, String> {
    let route = continuation_route(config_path, Route::new(["work", "continuation", work]));
    let result = json!({
        "compact": true,
        "work": work,
        "action": action,
        "goalRevision": record["revision"],
        "effect": if appended { "appended" } else { "unchanged" },
        "eventSha256": record["eventSha256"],
        "nextAction": {"type":"read","safe":true,"command":route["command"],
            "sameConfigRequired":route["sameConfigRequired"],
            "sameExecutableRequired":route["sameExecutableRequired"]},
    });
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        return Err("continuation mutation response exceeds the output budget".into());
    }
    Ok(result)
}

/// Project a validated full work response into the bounded default envelope.
///
/// The projection never slices a string or raw byte payload.  Detail is
/// omitted by field, and exact expandable references are copied as complete
/// values so `work expand` remains the recovery path.
pub(crate) fn project(
    response: &Value,
    config_path: &Path,
    invoked: &str,
) -> Result<Value, String> {
    let mut references = BTreeMap::new();
    collect_references(response, &mut references);
    if let Some(work) = response["work"].as_str() {
        for reference in references.values_mut() {
            super::expansion::attach_compact_log_routes(config_path, work, reference);
        }
    }
    let recovery = recovery_command(response, config_path, invoked, MAX_RESPONSE_BYTES - 2048);

    let mut result = Map::new();
    result.insert("compact".into(), json!(true));
    for key in ["status", "effect", "reason"] {
        copy_if_present(response, &mut result, key);
    }
    copy_if_present(response, &mut result, "work");
    copy_if_present(response, &mut result, "producer");
    if let Some(current) = response.pointer("/next/current") {
        result.insert("current".into(), current.clone());
    }
    copy_navigation(response, &mut result);
    if response["reason"]["code"] == "unreadable_candidate" {
        copy_if_present(response, &mut result, "nextAction");
    }
    for key in ["works", "unreadable"] {
        copy_if_present(response, &mut result, key);
    }
    if let Some(continuation) = response.get("continuation") {
        result.insert(
            "continuation".into(),
            compact_continuation(
                continuation,
                response["work"].as_str().unwrap_or(""),
                config_path,
            )?,
        );
    }
    if let Some(next) = response.get("next") {
        result.insert("next".into(), compact_next(next));
    }
    if let Some(help) = response
        .get("residual")
        .and_then(|value| value.get("humanHelp"))
    {
        result.insert("humanHelp".into(), help.clone());
        if let Some(action) = help.get("nextAction") {
            result.insert("nextAction".into(), action.clone());
        }
    }
    if let Some(obligations) = compact_obligations(response) {
        result.insert("obligations".into(), obligations);
    }
    if let Some(subject) = current_subject(response) {
        result.insert("currentSubject".into(), subject);
    }
    for key in ["recorder", "ledgerProducer", "recorderLimitation"] {
        copy_if_present(response, &mut result, key);
    }
    if let Some(presentation) = response.get("presentation") {
        result.insert("presentation".into(), compact_presentation(presentation));
    }
    result.insert(
        "references".into(),
        Value::Array(references.into_values().collect()),
    );
    result.insert("omitted".into(), omitted_fields());
    result.insert("truncated".into(), json!(false));
    result.insert("fullCommand".into(), recovery.argv_value().clone());
    if recovery.needs_config() {
        result.insert("fullCommandSameConfigRequired".into(), json!(true));
    }
    if recovery.needs_executable() {
        result.insert("fullCommandSameExecutableRequired".into(), json!(true));
    }

    let mut result = Value::Object(result);
    super::effective_action::insert(&mut result, response);
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        result["current"] = minimal_current(&result["current"]);
    }
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        if let Some(continuation) = response.get("continuation") {
            result["continuation"] = continuation_reference(
                continuation,
                response["work"].as_str().unwrap_or(""),
                config_path,
            );
            result["truncated"] = json!(true);
        }
    }
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        // Full preservation constraints are still available through fullCommand.
        // Both aliases must shrink together so neither can defeat the bound.
        if let Some(assignment) = result.pointer_mut("/humanHelp/preservationAssignment") {
            *assignment = preservation_summary(assignment);
        }
        if result
            .pointer("/next/packet/preservationAssignment")
            .is_some()
        {
            result["next"]["packet"] = Value::Null;
            result["next"]["requiresExpansion"] = json!(true);
            result["next"]["constraintsOmitted"] = json!(true);
        }
        let all_references = result["references"].as_array().cloned().unwrap_or_default();
        let representative = representative_references(&all_references);
        result["references"] = Value::Array(representative);
        result["referenceOmissions"] = json!(all_references
            .len()
            .saturating_sub(result["references"].as_array().map_or(0, Vec::len)));
        result["truncated"] = json!(true);
    }
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        if let Some(next) = result.get_mut("next") {
            if let Some(packet) = next.get_mut("packet") {
                *packet = assignment_summary(packet);
            }
        }
        result["omitted"] = json!([
            "residual detail",
            "assignment packet detail",
            "duplicated packet context and recovery context",
            "nonessential assignment fields"
        ]);
        result["truncated"] = json!(true);
    }
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        let next = minimal_next(&result["next"]);
        let actor = result["nextAction"]["actor"].clone();
        let references = representative_references(
            result["references"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        );
        result["next"] = next;
        result["nextAction"] = json!({
            "actor": actor,
            "command": Value::Null,
            "summary": "Open the full response with fullCommand."
        });
        if let Some(help) = result.get_mut("humanHelp") {
            *help = json!({
                "nextAction": help["nextAction"],
                "ownerDecision": help["ownerDecision"],
                "whatHappened": help["whatHappened"].as_str().map(|value| bounded_text(value, 512)),
                "preservationAssignment": help["preservationAssignment"],
                "preservationEvidence": help["preservationEvidence"],
                "checkInstruction": help["checkInstruction"],
            });
        }
        result
            .as_object_mut()
            .expect("compact object")
            .remove("reason");
        if let Some(remaining) = response["residual"]["remaining"].as_array() {
            result["obligations"] = json!({
                "remaining": remaining.iter().take(8).cloned().collect::<Vec<_>>(),
                "remainingOmissions": remaining.len().saturating_sub(8),
            });
        }
        result["references"] = Value::Array(references);
        result["omitted"] = json!(["large assignment and action detail; use fullCommand"]);
        result["truncated"] = json!(true);
    }
    if serialized_len(&result)? + 1 > MAX_RESPONSE_BYTES {
        let log_reference = log_tail::preferred(response, config_path);
        let mut emergency_next = minimal_next(&result["next"]);
        preserve_next_omission_markers(&result["next"], &mut emergency_next);
        let mut emergency = json!({
            "compact": true,
            "continuation": result["continuation"],
            "current": bounded_current_routes(&response["next"]["current"], config_path),
            "status": response["status"],
            "work": response["work"],
            "obligations": {"remaining": response["residual"]["remaining"].as_array().map(|items| items.iter().take(8).cloned().collect::<Vec<_>>()),
                "remainingOmissions": response["residual"]["remaining"].as_array().map_or(0, |items| items.len().saturating_sub(8))},
            "next": emergency_next,
            "nextAction": {"command": null, "summary": "Open the full response with fullCommand."},
            "humanHelp": {
                "ownerDecision": response["residual"]["humanHelp"]["ownerDecision"],
                "whatHappened": response["residual"]["humanHelp"]["whatHappened"].as_str().map(|text| bounded_text(text, 512)),
                "nextAction": {"actor": response["residual"]["humanHelp"]["nextAction"]["actor"],
                    "summary": response["residual"]["humanHelp"]["nextAction"]["summary"].as_str().map(|text| bounded_text(text, 512))},
                "preservationAssignment": preservation_summary(&response["residual"]["humanHelp"]["preservationAssignment"]),
                "checkInstruction": response["residual"]["humanHelp"]["checkInstruction"],
            },
            "presentation": {
                "state": response["presentation"]["state"],
                "exitState": response["presentation"]["exitState"],
                "progress": response["presentation"]["progress"],
                "terminal": response["presentation"]["terminal"],
                "goalProgress": compact_goal_progress(&response["presentation"]["goalProgress"]),
            },
            "fullCommand": recovery.argv_value().clone(),
            "fullCommandSameConfigRequired": recovery.needs_config(),
            "fullCommandSameExecutableRequired": recovery.needs_executable(),
            "omitted": ["large response detail; use fullCommand"],
            "truncated": true,
        });
        for key in ["works", "unreadable", "producer"] {
            copy_if_present(
                response,
                emergency.as_object_mut().expect("compact object"),
                key,
            );
        }
        copy_navigation(response, emergency.as_object_mut().expect("compact object"));
        if let Some(counts) = candidate_counts(response) {
            emergency["candidateCounts"] = counts;
        }
        omit_false_recovery_requirements(&mut emergency);
        emergency = super::effective_action::attach(&emergency);
        log_tail::retain_if_fits(&mut emergency, log_reference.as_ref(), config_path)?;
        if serialized_len(&emergency)? < MAX_RESPONSE_BYTES {
            return Ok(emergency);
        }
        let work = response["work"].as_str().filter(|value| value.len() <= 128);
        let assignment = response["next"]["assignment"]
            .as_str()
            .filter(|value| value.len() <= 128);
        let mut minimal = json!({
            "compact": true,
            "presentation": minimal_presentation(&response["presentation"]),
            "continuation": result["continuation"],
            "status": response["status"].as_str().unwrap_or("unresolved"),
            "current": bounded_current_routes(&response["next"]["current"], config_path),
            "work": work,
            "next": minimal_inspection_next(response, &result["next"], assignment),
            "nextAction": minimal_next_action(&result["nextAction"]),
            "humanHelp": minimal_human_help(&response["residual"]["humanHelp"]),
            "fullCommand": recovery.argv_value().clone(),
            "fullCommandSameConfigRequired": recovery.needs_config(),
            "fullCommandSameExecutableRequired": recovery.needs_executable(),
            "omitted": ["oversized response detail"],
            "truncated": true,
        });
        preserve_next_omission_markers(&response["next"], &mut minimal["next"]);
        preserve_next_omission_markers(&result["next"], &mut minimal["next"]);
        if let Some(obligations) = minimal_obligations(response) {
            minimal["obligations"] = obligations;
        }
        copy_navigation(response, minimal.as_object_mut().expect("compact object"));
        if let Some(counts) = candidate_counts(response) {
            minimal["candidateCounts"] = counts;
            minimal["omitted"] = json!(["candidate details; use fullCommand"]);
        }
        omit_false_recovery_requirements(&mut minimal);
        super::effective_action::insert(&mut minimal, response);
        preserve_grouped_route_alias(&mut minimal, response);
        retain_small_candidates(response, &mut minimal)?;
        log_tail::retain_if_fits(&mut minimal, log_reference.as_ref(), config_path)?;
        if serialized_len(&minimal)? < MAX_RESPONSE_BYTES {
            // The build identity is kept only while it still fits the bound.
            let mut identified = minimal.clone();
            copy_if_present(
                response,
                identified.as_object_mut().expect("compact object"),
                "producer",
            );
            if serialized_len(&identified)? < MAX_RESPONSE_BYTES {
                return Ok(identified);
            }
            return Ok(minimal);
        }
        // A pathological path or identifier must never make the bounded
        // endpoint emit an unbounded response.  Keep an executable argv prefix
        // and require the caller to supply the exact current config value.
        // The effective-action projection also carries this route. Reserve
        // space for both copies within the complete response budget.
        let recovery = recovery_command(response, config_path, invoked, 1024);
        let mut fallback = json!({
            "compact": true,
            "presentation": minimal_presentation(&response["presentation"]),
            "continuation": result["continuation"],
            "status": response["status"].as_str().unwrap_or("unresolved"),
            "current": bounded_current_routes(&response["next"]["current"], config_path),
            "work": work,
            "next": minimal_inspection_next(response, &result["next"], assignment),
            "nextAction": minimal_next_action(&result["nextAction"]),
            "humanHelp": minimal_human_help(&response["residual"]["humanHelp"]),
            "fullCommand": recovery.argv_value(),
            "fullCommandSameConfigRequired": recovery.needs_config(),
            "fullCommandSameExecutableRequired": recovery.needs_executable(),
            "omitted": ["oversized response detail; use the required current executable and config"],
            "truncated": true,
        });
        preserve_next_omission_markers(&response["next"], &mut fallback["next"]);
        preserve_next_omission_markers(&result["next"], &mut fallback["next"]);
        if let Some(obligations) = minimal_obligations(response) {
            fallback["obligations"] = obligations;
        }
        copy_navigation(response, fallback.as_object_mut().expect("compact object"));
        if let Some(counts) = candidate_counts(response) {
            fallback["candidateCounts"] = counts;
            fallback["omitted"] =
                json!(["candidate details; use the required current executable and config"]);
        }
        omit_false_recovery_requirements(&mut fallback);
        super::effective_action::insert(&mut fallback, response);
        preserve_grouped_route_alias(&mut fallback, response);
        retain_small_candidates(response, &mut fallback)?;
        log_tail::retain_if_fits(&mut fallback, log_reference.as_ref(), config_path)?;
        if serialized_len(&fallback)? + 1 > MAX_RESPONSE_BYTES {
            return Err("bounded recovery response exceeds the output budget".into());
        }
        return Ok(fallback);
    }
    Ok(result)
}

fn preserve_grouped_route_alias(output: &mut Value, response: &Value) {
    let original = &response["next"]["current"]["details"]["grouped"];
    if original.is_object() && output["effectiveAction"]["detail"] == *original {
        output["effectiveAction"]["detail"] = output["current"]["details"]["grouped"].clone();
    }
}

fn copy_navigation(response: &Value, output: &mut Map<String, Value>) {
    for key in ["selection", "history", "focus", "discovery"] {
        copy_if_present(response, output, key);
    }
}

fn omit_false_recovery_requirements(value: &mut Value) {
    for key in [
        "fullCommandSameConfigRequired",
        "fullCommandSameExecutableRequired",
    ] {
        if value[key] == false {
            value.as_object_mut().expect("compact object").remove(key);
        }
    }
}

fn preservation_summary(assignment: &Value) -> Value {
    if !assignment.is_object() {
        return Value::Null;
    }
    json!({
        "route": assignment["route"].as_str().filter(|value| value.len() <= 32),
        "quality": assignment["quality"].as_str().filter(|value| value.len() <= 32),
        "requirementsCount": assignment["requirements"].as_array().map_or(0, Vec::len),
        "requiresExpansion": true,
    })
}

fn minimal_human_help(help: &Value) -> Value {
    let mut result = Map::new();
    if let Some(owner_decision) = help.get("ownerDecision") {
        result.insert("ownerDecision".into(), bounded_value(owner_decision, 128));
    }
    if let Some(text) = help.get("whatHappened").and_then(Value::as_str) {
        result.insert("whatHappened".into(), json!(bounded_text_bytes(text, 512)));
    }
    if let Some(next_action) = help.get("nextAction") {
        let mut action = Map::new();
        if let Some(actor) = next_action.get("actor") {
            action.insert("actor".into(), bounded_value(actor, 128));
        }
        if let Some(summary) = next_action.get("summary").and_then(Value::as_str) {
            action.insert("summary".into(), json!(bounded_text_bytes(summary, 512)));
        }
        result.insert("nextAction".into(), Value::Object(action));
    }
    if let Some(assignment) = help.get("preservationAssignment") {
        result.insert(
            "preservationAssignment".into(),
            preservation_summary(assignment),
        );
    }
    if let Some(instruction) = help.get("checkInstruction").and_then(Value::as_str) {
        result.insert(
            "checkInstruction".into(),
            json!(bounded_text_bytes(instruction, 512)),
        );
    }
    Value::Object(result)
}

fn minimal_next_action(next_action: &Value) -> Value {
    let actor = next_action
        .get("actor")
        .map(|actor| bounded_value(actor, 128))
        .unwrap_or(Value::Null);
    let summary = next_action
        .get("summary")
        .and_then(Value::as_str)
        .map(|summary| bounded_text_bytes(summary, 512))
        .unwrap_or_else(|| "Open the full response with fullCommand.".into());
    json!({"actor": actor, "command": null, "summary": summary})
}

fn minimal_obligations(response: &Value) -> Option<Value> {
    let remaining = response["residual"]["remaining"].as_array()?;
    let mut selected = Vec::new();
    if let Some(disposition) = remaining
        .iter()
        .find(|item| item["obligation"] == "lead_disposition")
    {
        if serde_json::to_vec(disposition).is_ok_and(|bytes| bytes.len() <= 256) {
            selected.push(disposition.clone());
        }
    }
    for item in remaining {
        if selected.len() == 8 || selected.contains(item) {
            continue;
        }
        if serde_json::to_vec(item).is_ok_and(|bytes| bytes.len() <= 256) {
            selected.push(item.clone());
        }
    }
    Some(json!({
        "remaining": selected,
        "remainingOmissions": remaining.len().saturating_sub(selected.len()),
    }))
}

fn minimal_inspection_next(
    response: &Value,
    compact_next: &Value,
    assignment: Option<&str>,
) -> Value {
    let mut next = minimal_next(&response["next"]);
    next["action"] = json!("inspect");
    next["assignment"] = assignment.map_or(Value::Null, |value| json!(value));
    preserve_next_omission_markers(compact_next, &mut next);
    next
}

fn bounded_value(value: &Value, max_bytes: usize) -> Value {
    if serde_json::to_vec(value).is_ok_and(|bytes| bytes.len() <= max_bytes) {
        value.clone()
    } else if let Some(text) = value.as_str() {
        json!(bounded_text_bytes(text, max_bytes))
    } else {
        Value::Null
    }
}

fn bounded_text_bytes(value: &str, max_bytes: usize) -> String {
    let mut result = String::new();
    for character in value.chars() {
        if result.len().saturating_add(character.len_utf8()) > max_bytes.saturating_sub(3) {
            result.push('…');
            break;
        }
        result.push(character);
    }
    result
}

fn serialized_len(value: &Value) -> Result<usize, String> {
    serde_json::to_vec(value)
        .map(|bytes| bytes.len())
        .map_err(|error| error.to_string())
}

fn compact_obligations(response: &Value) -> Option<Value> {
    let residual = response.get("residual")?;
    let mut value = Map::new();
    for key in [
        "remaining",
        "doNotRepeat",
        "stillValid",
        "alreadyEstablished",
    ] {
        if let Some(item) = residual.get(key) {
            value.insert(key.to_owned(), item.clone());
        }
    }
    Some(Value::Object(value))
}

fn candidate_counts(response: &Value) -> Option<Value> {
    if response.get("works").is_none() && response.get("unreadable").is_none() {
        return None;
    }
    Some(json!({
        "works": response.get("works").and_then(Value::as_array).map_or(0, Vec::len),
        "unreadable": response.get("unreadable").and_then(Value::as_array).map_or(0, Vec::len),
    }))
}

fn omitted_fields() -> Value {
    json!([
        "residual detail",
        "assignment packet context",
        "duplicated context recovery detail"
    ])
}

fn representative_references(references: &[Value]) -> Vec<Value> {
    let mut result = Vec::new();
    for kind in ["ledger_history", "ledger_event", "check_log"] {
        if let Some(reference) = references
            .iter()
            .find(|reference| reference["kind"].as_str() == Some(kind))
        {
            result.push(reference.clone());
        }
    }
    result
}

fn bounded_text(value: &str, max: usize) -> String {
    let mut text = value.chars().take(max).collect::<String>();
    if text.chars().count() < value.chars().count() {
        text.push('…');
    }
    text
}

pub(crate) fn current_subject(response: &Value) -> Option<Value> {
    response
        .get("currentSubject")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| {
            response
                .get("residual")
                .and_then(|value| value.get("currentSubject"))
                .cloned()
        })
        .or_else(|| {
            response
                .get("next")
                .and_then(|value| value.get("currentSubject"))
                .cloned()
        })
        .or_else(|| {
            response
                .get("residual")
                .and_then(|value| value.get("context"))
                .and_then(|value| value.get("subject"))
                .cloned()
        })
}

fn copy_if_present(source: &Value, target: &mut Map<String, Value>, key: &str) {
    if let Some(value) = source.get(key) {
        target.insert(key.to_owned(), value.clone());
    }
}

fn collect_references(value: &Value, references: &mut BTreeMap<String, Value>) {
    match value {
        Value::Object(object) => {
            if object.get("exact") == Some(&Value::Bool(true))
                && object.get("id").and_then(Value::as_str).is_some_and(|_| {
                    matches!(
                        object.get("kind").and_then(Value::as_str),
                        Some("ledger_history" | "ledger_event" | "check_log")
                    )
                })
            {
                let id = object["id"].as_str().expect("checked reference id");
                references
                    .entry(id.to_owned())
                    .or_insert_with(|| value.clone());
            }
            object
                .values()
                .for_each(|child| collect_references(child, references));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| collect_references(child, references)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[cfg(test)]
#[path = "compact_tests.rs"]
mod tests;
