// Attaches verified current delivery or bounded navigation after a mutation.
// Cannot change the recorded effect; see `src/work/readable.rs`.
//! Bound navigation after a committed mutation; no extra state transition.
use crate::config::Loaded;
use serde_json::{json, Value};

/// This is only a display comparison. The existing grant verifier establishes
/// that the retained pre-permit context is the immediate predecessor.
pub(crate) fn permit_predecessor_matches(
    loaded: &Loaded,
    work: &str,
    assignment: &str,
    before: &Value,
    response: &Value,
) -> bool {
    let Ok(ledger) = super::resolve(loaded, work) else {
        return false;
    };
    let Ok(Some(transition)) =
        super::permit_delivery::verified_transition(loaded, work, assignment, &ledger, None, false)
    else {
        return false;
    };
    before["binding"] == transition.before["current"]["binding"]
        && response["currentDelivery"]["binding"] == transition.current["current"]["binding"]
        && response["eventSha256"] == transition.event["eventSha256"]
}

pub(crate) fn attach(loaded: &Loaded, work: &str, next: &Value, response: &mut Value) {
    let Some(binding) = next["current"]["binding"].as_str() else {
        return;
    };
    if next["action"] == "done"
        || response["projectionError"].is_string()
        || response["diagnostic"].is_object()
    {
        return;
    }
    // A successful transition can deliver the next actor's verified current
    // context with its forms. The old compact route remains the truthful
    // fallback when current detail cannot be delivered within its own bound.
    if let Ok(mut delivery) = super::readable::current(loaded, work) {
        super::recipient_handoff::decorate(loaded, &mut delivery);
        if delivery["binding"] == binding
            && (delivery["complete"] == true
                || delivery["recipientHandoff"]["state"] == "required_context_missing")
        {
            super::readable::public_delivery(&mut delivery);
            let mut candidate = response.clone();
            candidate.as_object_mut().unwrap().remove("effectiveAction");
            candidate["current"] = next["current"].clone();
            candidate["actionForms"] = delivery["actionForms"].clone();
            let missing = delivery["recipientHandoff"]["state"] == "required_context_missing";
            candidate["currentDelivery"] = delivery;
            if missing {
                if let Some(current) = candidate["current"].as_object_mut() {
                    current.remove("actionForm");
                }
                if let Some(current) = candidate
                    .pointer_mut("/next/current")
                    .and_then(Value::as_object_mut)
                {
                    current.remove("actionForm");
                }
            }
            candidate = super::effective_action::attach(&candidate);
            if missing {
                candidate["effectiveAction"]["requiresDetail"] = json!(true);
                candidate["effectiveAction"]["blocker"] =
                    candidate["currentDelivery"]["effectiveAction"]["blocker"].clone();
            }
            // The normal same-host route validates the session and assignment.
            // Only attach it to the matching current spawn and retain it whole.
            if candidate["next"]["action"] == "spawn"
                && candidate["next"]["assignment"] == next["assignment"]
                && candidate["currentDelivery"]["recipient"]["assignment"] == next["assignment"]
            {
                let full_next = json!({"next": next});
                if let Some(route) =
                    crate::session_goal::same_host_child_route(loaded, work, &full_next)
                {
                    candidate["next"]["prepareChild"] = route;
                    if size(&candidate) > super::readable::MAX_GROUPED_BYTES {
                        candidate["next"]
                            .as_object_mut()
                            .unwrap()
                            .remove("prepareChild");
                    }
                }
            }
            if size(&candidate) <= super::readable::MAX_GROUPED_BYTES {
                *response = candidate;
                return;
            }
        }
    }
    let mut candidate = response.clone();
    candidate.as_object_mut().unwrap().remove("effectiveAction");
    candidate["current"] = super::compact::minimal_current(&next["current"]);
    candidate["actionForms"] = super::action_forms::full(loaded, work, next, binding);
    if next["action"] == "spawn" && matches!(next["role"].as_str(), Some("worker" | "reviewer")) {
        let role = next["role"].as_str().unwrap_or_default();
        super::recipient_handoff::withhold(&mut candidate["actionForms"], role);
        candidate["actionForms"]["state"] = json!("required_context_missing");
        candidate["actionForms"]["reason"] = json!({"code":"required_context_missing",
            "detail":"current recipient instructions or evidence could not be read"});
        if let Some(current) = candidate["current"].as_object_mut() {
            current.remove("actionForm");
        }
        candidate["recipientHandoff"] = json!({"version":1,"state":"required_context_missing",
            "missing":"current recipient instructions or evidence could not be read",
            "recovery":next["current"]["details"]["grouped"],
            "meaning":"Read the current scoped material before dependent mutation or approval."});
    }
    candidate = super::effective_action::attach(&candidate);
    if candidate["recipientHandoff"]["state"] == "required_context_missing" {
        candidate["effectiveAction"]["requiresDetail"] = json!(true);
        candidate["effectiveAction"]["blocker"] = json!({"code":"required_context_missing",
            "detail":"current recipient instructions or evidence could not be read"});
    }
    if size(&candidate) <= super::compact::MAX_RESPONSE_BYTES {
        *response = candidate;
        return;
    }
    // The existing effectiveAction carries the same executable forms. Avoid
    // duplicating every argv when that alone exceeds the bounded response.
    candidate.as_object_mut().unwrap().remove("actionForms");
    candidate["effectiveAction"]["source"]["location"] = json!("effectiveAction");
    if size(&candidate) <= super::compact::MAX_RESPONSE_BYTES {
        *response = candidate;
        return;
    }
    // Exact mutation evidence has priority at the bound. Keep one small current
    // action route; complete instructions/evidence still use their existing reads.
    let mut candidate = response.clone();
    candidate.as_object_mut().unwrap().remove("effectiveAction");
    candidate["current"] = json!({
        "binding":binding, "action":next["current"]["action"],
        "readiness":next["current"]["readiness"],
        "details":{"grouped":next["current"]["details"]["grouped"]},
        "actionForm":{"state":next["current"]["actionForm"]["state"]},
    });
    candidate = super::effective_action::attach(&candidate);
    if next["action"] == "spawn" && matches!(next["role"].as_str(), Some("worker" | "reviewer")) {
        candidate["effectiveAction"]["exists"] = json!(false);
        candidate["effectiveAction"]["kind"] = Value::Null;
        candidate["effectiveAction"]["actorAction"] = json!("none");
        candidate["effectiveAction"]["state"] = json!("blocked");
        candidate["effectiveAction"]["requiresDetail"] = json!(true);
        candidate["effectiveAction"]["blocker"] = json!({"code":"required_context_missing",
            "detail":"current recipient instructions or evidence could not be read"});
        candidate["recipientHandoff"] = json!({"version":1,"state":"required_context_missing",
            "missing":"current recipient instructions or evidence could not be read",
            "recovery":next["current"]["details"]["grouped"]});
    }
    if size(&candidate) <= super::compact::MAX_RESPONSE_BYTES {
        *response = candidate;
    }
}

fn size(value: &Value) -> usize {
    serde_json::to_vec(value)
        .expect("navigation response is serializable")
        .len()
        + 1
}
