// Projects a read-only handoff for the current ordinary recipient.
// Refuses changed or unreadable required facts; see `src/work/readable.rs`.
//! A handoff is a comparison of current public facts, not a grant or receipt.

use crate::{config::Loaded, evidence::hash};
use serde_json::{json, Value};

fn eligible(detail: &Value) -> bool {
    detail["kind"] == "work_detail"
        && detail["actionForms"]["state"] == "pending_assignment"
        && matches!(
            detail["recipient"]["role"].as_str(),
            Some("worker" | "reviewer")
        )
        && detail["recipient"]["assignment"].is_string()
        && detail["actionForms"]["assignment"] == detail["recipient"]["assignment"]
}

fn optional_goal(detail: &Value) -> bool {
    // A context-only parent Goal is not a requirement of an ordinary Work.
    // A project named contract is separately bound below, not discarded with
    // the optional native-session view.
    detail["sections"]["tasks"]["overall"] == "not_requested"
        || detail["sections"]["assignment"]["assignment"]["basisSha256"].is_null()
        || detail["projectGoalProgress"].is_object()
}

fn tasks_visible(detail: &Value) -> bool {
    !matches!(
        detail["sections"]["tasks"]["overall"].as_str(),
        None | Some("unavailable" | "not_requested")
    )
}

fn required_guidance_incomplete(guidance: &Value) -> bool {
    // Memory item IDs are SHA-256 digests. Phase guidance uses `phase:` IDs,
    // and an unrecognized omission remains required until it can be read.
    // The unmodified guidance still participates in the recipient identity.
    let mut required = guidance.clone();
    if let Some(overflow) = required.get_mut("overflow").and_then(Value::as_array_mut) {
        overflow.retain(|item| {
            item["reference"]["kind"] == "phase_guidance"
                || !item["reference"]["itemId"]
                    .as_str()
                    .is_some_and(valid_digest)
        });
    }
    if let Some(unavailable) = required
        .get_mut("unavailable")
        .and_then(Value::as_array_mut)
    {
        unavailable.retain(|item| !item["itemId"].as_str().is_some_and(valid_digest));
    }
    super::readable::incomplete_instruction_material(&required)
}

fn instructions_complete(detail: &Value) -> bool {
    let recipient = &detail["recipientContext"];
    if recipient["available"] != true
        || recipient["complete"] != true
        || super::readable::instruction_body(&recipient["profile"]).is_none()
        || !recipient["rules"].as_array().is_some_and(|rules| {
            rules
                .iter()
                .all(|rule| super::readable::instruction_body(rule).is_some())
        })
    {
        return false;
    }
    if recipient
        .get("guidance")
        .is_some_and(required_guidance_incomplete)
    {
        return false;
    }
    for field in [
        "architectureContract",
        "capabilities",
        "projectLessons",
        "specialistExperience",
    ] {
        if recipient
            .get(field)
            .is_some_and(super::readable::incomplete_instruction_material)
        {
            return false;
        }
    }
    true
}

fn identity(detail: &Value, optional: bool) -> Option<String> {
    if !eligible(detail)
        || !super::readable::evidence_complete(&detail["sections"]["evidence"])
        || !instructions_complete(detail)
        || detail["projectGoalProgress"]["state"] == "unavailable"
        || optional != optional_goal(detail)
        || (!optional && !tasks_visible(detail))
    {
        return None;
    }
    let content = super::readable::public_context_identities(detail)?;
    let assignment = &detail["sections"]["assignment"];
    let head = assignment["residual"]["snapshot"]["headEventSha256"].as_str()?;
    let inputs = assignment["residual"]["snapshot"]["inputsSha256"].as_str()?;
    let subject = assignment["assignment"]["context"]["subject"]["sha256"].as_str()?;
    let work = detail["work"].as_str()?;
    let required_goal = if optional {
        Value::Null
    } else {
        content["tasksSha256"].clone()
    };
    let facts = json!({"version":1,"work":work,"recipient":detail["recipient"],
        "subject":subject,"ledgerHead":head,"inputs":inputs,
        "recipientSha256":content["recipientSha256"],
        "assignmentContentSha256":content["assignmentContentSha256"],
        "evidenceContentSha256":content["evidenceContentSha256"],
        "requiredGoal":required_goal,"projectGoalProgress":detail.get("projectGoalProgress")});
    Some(hash::value(&facts))
}

/// The complete grouped delivery can be retained even if a smaller public
/// actor projection cannot classify it. This is still a content check, not a
/// read receipt or host permission.
pub(crate) fn verified_complete(detail: &Value) -> bool {
    identity(detail, optional_goal(detail)).is_some()
}

fn task_digest(detail: &Value) -> Option<String> {
    tasks_visible(detail)
        .then(|| super::readable::public_context_identities(detail))
        .flatten()?
        .get("tasksSha256")?
        .as_str()
        .map(str::to_owned)
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn recovery(loaded: &Loaded, work: &str) -> Value {
    let mut route =
        crate::emitted::Route::new(["work", "detail", work, "--view", "action", "--json"])
            .config(&loaded.path)
            .within(1024)
            .command_json();
    crate::emitted::complete_known(&mut route, &loaded.path);
    route["readOnly"] = json!(true);
    route
}

/// Preserve only a role's explicit report of a block when material is absent.
pub(crate) fn withhold(forms: &mut Value, role: &str) {
    let Some(object) = forms.as_object_mut() else {
        return;
    };
    for key in [
        "beforeEditing",
        "currentGrant",
        "nextRequest",
        "productManaged",
        "fillRoute",
    ] {
        object.remove(key);
    }
    if let Some(choices) = object.get_mut("choices").and_then(Value::as_array_mut) {
        choices.retain(|choice| match role {
            "worker" => choice["label"] == "blocked",
            "reviewer" => choice["label"] == "unavailable",
            _ => false,
        });
    }
}

pub(crate) fn decorate(loaded: &Loaded, detail: &mut Value) {
    if !eligible(detail) {
        return;
    }
    let work = detail["work"].as_str().unwrap_or_default().to_owned();
    let role = detail["recipient"]["role"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let optional = optional_goal(detail);
    if let Some(core) = identity(detail, optional) {
        let token = if optional {
            let tasks = task_digest(detail).unwrap_or_else(|| "u".into());
            let envelope = hash::value(&json!({"facts":core,"offeredTasks":tasks}));
            format!("o1-{envelope}-{tasks}")
        } else {
            format!("r1-{core}")
        };
        let mut command =
            crate::emitted::Route::new(["work", "detail", &work, "--context", &token, "--json"])
                .config(&loaded.path)
                .within(1024)
                .argv_json();
        if !crate::emitted::complete_known(&mut command, &loaded.path) {
            crate::emitted::omit_commands(&mut command);
        }
        detail["recipientHandoff"] = json!({"version":1,"state":"conditional_read",
            "meaning":"If these forms are transferred to a session where their delivery is not verified, run this read before acting. A verified delivery in the acting session keeps its current direct forms.",
            "command":command,"readOnly":true,"optionalSessionGoal":if optional { "not_bound_by_this_handoff" } else { "required" }});
    } else {
        let unreadable = detail["sections"]["evidence"]["items"].as_array().and_then(|items| {
            items.iter().find_map(|item| ["artifact", "stdout", "stderr"].iter().find_map(|field| {
                let body = &item[*field];
                (body.is_object() && (body["readable"] != true || body["complete"] != true)).then(|| {
                    (format!("required evidence {} for event {} is not completely readable ({})", field,
                        item["eventSha256"].as_str().unwrap_or("unknown"),
                        body["reason"].as_str().unwrap_or("unavailable")),
                        body["access"]["legacySection"].clone())
                })
            }))
        });
        let (missing, read) = if let Some((reason, route)) = unreadable {
            (reason, route)
        } else if !super::readable::evidence_complete(&detail["sections"]["evidence"]) {
            (
                "required evidence is not completely readable".into(),
                recovery(loaded, &work),
            )
        } else if detail["projectGoalProgress"]["state"] == "unavailable"
            || (!optional && !tasks_visible(detail))
        {
            (
                "required named Goal context is unavailable".into(),
                recovery(loaded, &work),
            )
        } else {
            let access = &detail["recipientContext"]["profile"]["access"];
            ("required recipient instructions or assignment context are unavailable or incomplete".into(),
                if access.is_object() { access.clone() } else { recovery(loaded, &work) })
        };
        detail["recipientHandoff"] = json!({"version":1,"state":"required_context_missing",
            "missing":missing,"recovery":read,
            "meaning":"Use the scoped route to inspect the missing material; it may be unavailable at the existing bound. Do not use dependent mutation or approval forms."});
        withhold(&mut detail["actionForms"], &role);
        withhold(&mut detail["effectiveAction"], &role);
        detail["actionForms"]["state"] = json!("required_context_missing");
        detail["actionForms"]["reason"] =
            json!({"code":"required_context_missing","detail":missing});
        detail["effectiveAction"]["requiresDetail"] = json!(true);
        detail["effectiveAction"]["exists"] = json!(false);
        detail["effectiveAction"]["kind"] = Value::Null;
        detail["effectiveAction"]["actorAction"] = json!("none");
        detail["effectiveAction"]["delegation"] = Value::Null;
        detail["effectiveAction"]["state"] = json!("blocked");
        detail["effectiveAction"]["blocker"] =
            json!({"code":"required_context_missing","detail":missing});
    }
}

pub(crate) fn verify(detail: &mut Value, expected: &str) -> Result<(), String> {
    let parts = expected.split('-').collect::<Vec<_>>();
    let (optional, core, previous_tasks) = match parts.as_slice() {
        ["o1", core, tasks] if valid_digest(core) && (*tasks == "u" || valid_digest(tasks)) => {
            (true, *core, Some(*tasks))
        }
        ["r1", core] if valid_digest(core) => (false, *core, None),
        _ => {
            return Err(
                "malformed recipient handoff; inspect the original assignment before acting".into(),
            )
        }
    };
    if detail["actionForms"]["state"] == "native_selector_conflict" {
        return Err("native session selectors conflict; no action was taken; resolve the host session before reading the assignment".into());
    }
    let current_tasks = task_digest(detail);
    let changed_visible_tasks = optional
        && previous_tasks != Some("u")
        && current_tasks
            .as_deref()
            .is_some_and(|current| Some(current) != previous_tasks);
    let current_core = identity(detail, optional).map(|facts| {
        if optional {
            hash::value(&json!({"facts":facts,"offeredTasks":previous_tasks}))
        } else {
            facts
        }
    });
    if current_core.as_deref() != Some(core) || changed_visible_tasks {
        return Err("recipient handoff changed or required context is unavailable; no action was taken; inspect the original assignment before acting".into());
    }
    detail["recipientHandoff"]["state"] = json!("verified_current_session");
    detail["recipientHandoff"]["meaning"] = json!("The current receiving-session required facts match the offered handoff. Use the current forms in this detail; this read grants no permission.");
    if optional {
        detail["recipientHandoff"]["optionalSessionGoal"] =
            json!(match (previous_tasks, current_tasks) {
                (_, None) => "unavailable",
                (Some("u"), _) => "unknown_at_delivery",
                _ => "matched",
            });
    }
    Ok(())
}

/// Classify required current content independently of the grouped wire limit.
/// A paged read is a condition on the displayed forms, not a read receipt.
pub(crate) fn navigation(
    loaded: &Loaded,
    work: &str,
    binding: &str,
    public_detail_fits: impl FnOnce(&Value) -> bool,
) -> Option<Value> {
    match super::readable::current_for_navigation(loaded, work) {
        Ok((mut detail, fits)) => {
            if detail["binding"] != binding {
                return Some(json!({"version":1,"state":"required_context_missing",
                    "missing":"current assignment changed during navigation",
                    "recovery":null,
                    "meaning":"Refresh the current assignment before dependent mutation or approval."}));
            }
            decorate(loaded, &mut detail);
            if detail["recipientHandoff"]["state"] == "required_context_missing" {
                return Some(detail["recipientHandoff"].clone());
            }
            let fits = fits && public_detail_fits(&detail);
            if !fits && verified_complete(&detail) {
                return Some(section_reads(loaded, work, binding));
            }
            if !fits {
                return Some(json!({"version":1,"state":"required_context_missing",
                    "missing":"current required instructions or evidence could not be verified",
                    "recovery":null,
                    "meaning":"Inspect the existing scoped section routes before dependent mutation or approval."}));
            }
            None
        }
        Err(_) => Some(json!({"version":1,"state":"required_context_missing",
            "missing":"current required instructions or evidence could not be read",
            "recovery":null,
            "meaning":"Inspect the existing scoped section routes before dependent mutation or approval."})),
    }
}

pub(crate) fn section_reads(loaded: &Loaded, work: &str, binding: &str) -> Value {
    let mut route = crate::emitted::Route::new(["work", "next", work, "--full", "--json"])
        .config(&loaded.path)
        .within(1024)
        .command_json();
    crate::emitted::complete_known(&mut route, &loaded.path);
    route["readOnly"] = json!(true);
    json!({"version":1,"state":"section_reads_required",
        "binding":binding,"recovery":route,
        "meaning":"Follow the current full-next route. Stop if its Work or binding differs from this handoff. Read every assignment, evidence, recipient and applicable task section page and verify its binding, offsets, lengths and hashes before using current forms. This guidance records no read or permission."})
}

pub(crate) fn apply_navigation(value: &mut Value, role: &str, missing: Value) {
    if missing["state"] == "section_reads_required" {
        for pointer in ["/current/details", "/next/current/details"] {
            if let Some(details) = value.pointer_mut(pointer).and_then(Value::as_object_mut) {
                details.remove("grouped");
            }
        }
        for pointer in [
            "/actionForms",
            "/effectiveAction",
            "/current/actionForm",
            "/next/current/actionForm",
        ] {
            if let Some(forms) = value.pointer_mut(pointer).filter(|forms| forms.is_object()) {
                forms["requiresDetail"] = json!(true);
                if forms["beforeEditing"].is_object() {
                    forms["beforeEditing"]["requiresDetail"] = json!(true);
                }
                if pointer == "/effectiveAction" {
                    forms["detail"] = json!({"route":"recipientHandoff.recovery",
                        "summary":"Read and verify the required current section pages before using forms."});
                } else if pointer != "/actionForms" {
                    forms["detail"] = json!({"binding":missing["binding"],
                        "route":"recipientHandoff.recovery",
                        "summary":"Read and verify the required current section pages before using forms."});
                }
            }
        }
        value["recipientHandoff"] = missing;
        return;
    }
    for pointer in [
        "/actionForms",
        "/effectiveAction",
        "/current/actionForm",
        "/next/current/actionForm",
    ] {
        if let Some(forms) = value.pointer_mut(pointer).filter(|forms| forms.is_object()) {
            withhold(forms, role);
            if pointer != "/effectiveAction" {
                forms["state"] = json!("required_context_missing");
                forms["reason"] =
                    json!({"code":"required_context_missing","detail":missing["missing"]});
            }
        }
    }
    let action = &mut value["effectiveAction"];
    if action.is_object() {
        action["exists"] = json!(false);
        action["kind"] = Value::Null;
        action["actorAction"] = json!("none");
        action["delegation"] = Value::Null;
        action["command"] = Value::Null;
        action["state"] = json!("blocked");
        action["requiresDetail"] = json!(true);
        action["blocker"] = json!({"code":"required_context_missing","detail":missing["missing"]});
    }
    value["recipientHandoff"] = missing;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_memory_omissions_preserve_required_guidance_checks() {
        let memory = "a".repeat(64);
        let mut guidance = json!({
            "items": [],
            "overflow": [{"reference": {"itemId": memory}}],
            "unavailable": [{"itemId": "b".repeat(64)}]
        });
        assert!(!required_guidance_incomplete(&guidance));

        guidance["overflow"][0]["reference"]["kind"] = json!("phase_guidance");
        assert!(required_guidance_incomplete(&guidance));
        guidance["overflow"][0]["reference"]
            .as_object_mut()
            .unwrap()
            .remove("kind");
        guidance["overflow"][0]["reference"]["itemId"] = json!("phase:implementation");
        assert!(required_guidance_incomplete(&guidance));
        guidance["overflow"] = json!([]);
        guidance["unavailable"][0]["itemId"] = json!("phase:implementation");
        assert!(required_guidance_incomplete(&guidance));
        guidance["unavailable"][0]["itemId"] = json!("unknown");
        assert!(required_guidance_incomplete(&guidance));

        guidance["unavailable"] = json!([]);
        guidance["items"] = json!([{"content": null, "sha256": "incomplete"}]);
        assert!(required_guidance_incomplete(&guidance));
    }
}
