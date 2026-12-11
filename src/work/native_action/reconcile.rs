// Inspects and reconciles current native operations.
// Refuses invalid journal statuses; see `src/work/native_action.rs`.
//! Bounded, read-only inspection of the current native operation. The result
//! omits prompts, stderr, result text and machine-local journal paths.

use super::*;

pub(super) fn inspect(loaded: &Loaded, work: &str, current: &Value) -> Result<Value, String> {
    let identity = assignment_identity(current)?;
    let role = current["role"]
        .as_str()
        .ok_or("current native assignment has no role")?;
    let agent = current["agent"]
        .as_str()
        .ok_or("current native assignment has no agent")?;
    let paths = journal_paths_readonly(
        loaded,
        work,
        &identity.assignment,
        current["packet"]["substitution"].is_object(),
    )?;
    let journal_path = paths.as_ref().map(|paths| paths.journal.clone());
    let journal = match paths {
        Some(paths) => read_journal(&paths.journal)?,
        None => None,
    };
    let Some(journal) = journal else {
        return Ok(json!({
            "work": work,
            "assignment": identity.assignment,
            "effect": "no-change",
            "status": "not_started",
            "reconciliation": "no_record",
            "nextAction": {"type": "execute_current", "safe": true},
        }));
    };
    let status = journal["status"]
        .as_str()
        .ok_or("native journal has no status")?;
    let exact = verify_journal(&journal, work, &identity, role, agent);
    let eligible = super::delivery::validate_saved(
        loaded,
        work,
        &identity.assignment,
        current,
        None,
        &journal,
    );
    if matches!(status, "completed" | "started" | "running") && eligible.is_err() {
        return match super::retained::uncredited(loaded, work, current, &journal) {
            Ok(value) => Ok(value),
            Err(_) => Ok(json!({"work":work,"assignment":identity.assignment,
                "effect":"no-change","status":status,"credit":"none",
                "reconciliation":"retained_unavailable",
                "result":{"state":"unavailable"},
                "nextAction":{"type":"none","readOnly":true},
                "meaning":"current read authority or intact retained source proof is unavailable"})),
        };
    }
    if status != "completed" {
        exact?;
    }
    let liveness = match recovery::liveness(&journal) {
        ProcessLiveness::Alive => "alive",
        ProcessLiveness::Ended => "ended",
        ProcessLiveness::Uncertain => "uncertain",
    };
    let observation = &journal["observation"];
    let diagnostic = diagnostic_projection(observation);
    let commands = observation["commands"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .take(8)
                .map(|item| {
                    json!({
                        "status": item["status"],
                        "exitCode": item["exitCode"],
                        "invocationSha256": item["invocationSha256"],
                        "hostItemId": item["hostItemId"],
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let command_count = observation["commands"].as_array().map_or(0, Vec::len);
    let result_state = if status == "completed" {
        "retained_pending_submission"
    } else if journal
        .get("provisionalFinalResult")
        .is_some_and(|value| !value.is_null())
    {
        "provisional"
    } else {
        "none"
    };
    let result_bytes = if status == "completed" {
        journal_result(&journal)
            .and_then(|bytes| {
                super::journal::verify_result_integrity(&journal, &bytes, false)?;
                Ok(bytes)
            })
            .ok()
    } else {
        journal
            .get("provisionalFinalResult")
            .and_then(|value| serde_json::to_vec(value).ok())
            .filter(|bytes| {
                journal["provisionalFinalResultBytes"].as_str() == Some(hex_encode(bytes).as_str())
            })
    };
    // Validate only exact retained provisional bytes. Completed results have
    // an observation envelope and their existing replay gates remain
    // authoritative. This diagnosis never grants recovery rights.
    let validation = if result_state == "provisional" {
        let selected = (current["receiptBackedReview"] == true)
            .then(|| crate::work::details::managed_required_assignment(loaded, work, current))
            .transpose()?;
        let receipts = selected
            .as_ref()
            .and_then(|value| value["sections"]["evidence"].get("reviewReceipts"));
        match result_bytes
            .as_ref()
            .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        {
            Some(value) => {
                match result::validate_final_result_for_delivery(role, &value, receipts) {
                    Ok(_) => json!({"state": "valid", "reason": null}),
                    Err(reason) => json!({"state": "invalid", "reason": reason}),
                }
            }
            None => json!({
                "state": "unavailable",
                "reason": "retained result integrity could not be verified",
            }),
        }
    } else {
        Value::Null
    };
    let (reconciliation, next_action) = if matches!(status, "started" | "running")
        && journal
            .get("priorFailure")
            .is_some_and(|value| !value.is_null())
    {
        (
            "inspection_required",
            action(
                loaded,
                work,
                "inspect_effects",
                false,
                Some("bounded provider retry was already used"),
            ),
        )
    } else {
        match status {
            "not_started" if start_failure::relaunchable(&journal) => {
                let relaunched = journal_path
                    .as_deref()
                    .is_some_and(start_failure::prior_relaunch);
                (
                    "relaunch_ready",
                    relaunch_action(loaded, work, &journal, relaunched),
                )
            }
            "not_started" => (
                "inspection_required",
                action(
                    loaded,
                    work,
                    "inspect_effects",
                    false,
                    Some("native start failure is not a pre-thread, no-effect failure"),
                ),
            ),
            "completed" => match validate_completed_observation(&journal).and_then(|_| {
                let bytes = journal_result(&journal)?;
                super::journal::verify_result_integrity(&journal, &bytes, false)
            }) {
                Ok(()) => (
                    "replay_ready",
                    action(loaded, work, "replay_saved", true, None),
                ),
                Err(error) => (
                    "inspection_required",
                    action(loaded, work, "inspect_effects", false, Some(&error)),
                ),
            },
            "started" | "running" if result_state == "provisional" => {
                if role == "worker" && liveness == "ended" {
                    match recovery::validate_provisional_observation(&journal) {
                        Ok(()) => (
                            "resume_ready",
                            action(loaded, work, "resume_current", true, None),
                        ),
                        Err(error) => (
                            "inspection_required",
                            action(loaded, work, "inspect_effects", false, Some(&error)),
                        ),
                    }
                } else {
                    (
                        "inspection_required",
                        action(
                            loaded,
                            work,
                            "inspect_effects",
                            false,
                            Some("native execution is alive, uncertain, or reviewer-owned"),
                        ),
                    )
                }
            }
            "started" if role == "worker" && journal["threadId"].is_string() => (
                "resume_ready",
                action(loaded, work, "resume_current", true, None),
            ),
            "running"
                if role == "worker" && liveness == "ended" && journal["threadId"].is_string() =>
            {
                (
                    "resume_ready",
                    action(loaded, work, "resume_current", true, None),
                )
            }
            "running" if liveness == "alive" => {
                ("wait", action(loaded, work, "wait_existing", false, None))
            }
            "started" | "running" => (
                "inspection_required",
                action(
                    loaded,
                    work,
                    "inspect_effects",
                    false,
                    Some("native execution identity or resume thread is unavailable"),
                ),
            ),
            _ => return Err("native assignment journal has an invalid status".into()),
        }
    };
    let mut response = json!({
        "work": work,
        "assignment": identity.assignment,
        "effect": "no-change",
        "status": status,
        "operationId": journal["operationId"],
        "process": {
            "liveness": liveness,
            "exitCode": observation["process"]["code"],
            "signal": observation["process"]["signal"],
            "timedOut": observation["process"]["timedOut"],
        },
        "observation": {
            "turn": turn_projection(observation),
            "diagnostic": diagnostic,
            "coverageGaps": observation["coverageGaps"],
            "commandCount": command_count,
            "commands": commands,
            "unobservedItemCount": observation["unobservedItemCount"],
            "usage": observation["usage"],
        },
        "result": {
            "state": result_state,
            "validation": validation,
            "sha256": result_bytes.as_ref().map(|bytes| hash::bytes(bytes)),
            "bytes": result_bytes.as_ref().map(Vec::len),
        },
        "reconciliation": reconciliation,
        "nextAction": next_action,
    });
    if result_state == "provisional" {
        if let Ok(value) = super::retained::uncredited(loaded, work, current, &journal) {
            response["result"]["uncreditedSource"] = value["nextAction"]["source"].clone();
        }
    }
    Ok(response)
}

fn turn_projection(observation: &Value) -> &'static str {
    match observation["turn"].as_str() {
        Some("completed") => "completed",
        Some("failed") => "failed",
        Some("interrupted") => "interrupted",
        _ => "unknown",
    }
}

/// Read only the fixed diagnostic envelope emitted by the current native
/// producer. Journals from before the envelope existed, and malformed or
/// hostile diagnostic values, remain explicitly unknown.
fn diagnostic_projection(observation: &Value) -> Value {
    let Some(value) = observation.get("diagnostic") else {
        return json!({"status": "unknown"});
    };
    let Some(object) = value.as_object() else {
        return json!({"status": "unknown"});
    };
    let Some(status) = object.get("status").and_then(Value::as_str) else {
        return json!({"status": "unknown"});
    };
    if status == "unknown" {
        return json!({"status": "unknown"});
    }
    if status != "observed" {
        return json!({"status": "unknown"});
    }
    let Some(codes) = object.get("codes").and_then(Value::as_array) else {
        return json!({"status": "unknown"});
    };
    if codes.len() > 6 {
        return json!({"status": "unknown"});
    }
    let mut projected_codes = Vec::new();
    for code in codes.iter().take(6) {
        let Some(code) = code.as_str().filter(|code| {
            matches!(
                *code,
                "no_stdout"
                    | "stderr_nonempty"
                    | "git_precondition"
                    | "host_permission_denied"
                    | "turn_failed"
                    | "provider_error"
            )
        }) else {
            return json!({"status": "unknown"});
        };
        if !projected_codes.contains(&code) {
            projected_codes.push(code);
        }
    }
    let Some(stdout_bytes) = object
        .get("stdoutBytes")
        .and_then(Value::as_u64)
        .filter(|bytes| *bytes <= 1_048_576)
    else {
        return json!({"status": "unknown"});
    };
    let Some(stderr_bytes) = object
        .get("stderrBytes")
        .and_then(Value::as_u64)
        .filter(|bytes| *bytes <= 1_048_576)
    else {
        return json!({"status": "unknown"});
    };
    json!({
        "status": "observed",
        "codes": projected_codes,
        "stdoutBytes": stdout_bytes,
        "stderrBytes": stderr_bytes,
    })
}

/// The one route for a pre-thread, no-effect start failure: the same
/// assignment starts again with every recorded launch value. Only a host
/// permission denial offers another sandbox, as a placeholder the human
/// fills; the product neither picks a wider sandbox nor runs it unasked. A
/// second relaunch of the same assignment is not safe to repeat automatically.
fn relaunch_action(loaded: &Loaded, work: &str, journal: &Value, relaunched: bool) -> Value {
    let route = start_failure::route(work, journal, &loaded.path).within(2048);
    let denied = start_failure::permission_denied(journal);
    let mut action = json!({
        "type": "execute_current",
        "safe": !denied && !relaunched,
        "command": route.argv_value(),
        "sameConfigRequired": route.needs_config(),
        "sameExecutableRequired": route.needs_executable(),
    });
    if denied {
        let choices = start_failure::sandbox_choices(journal);
        action["placeholders"] = json!(["SANDBOX_MODE"]);
        action["inputConstraints"] = json!({
            "SANDBOX_MODE": {
                "type": "string",
                "allowedValues": choices,
                "example": choices.first(),
                "meaning": "the sandbox the human chooses for this relaunch; the recorded sandbox is not offered because it is the one that failed",
            }
        });
        action["reason"] = json!("the host printed a sandbox write denial; a provider config, auth or session read refusal prints the same errno text, so the two cannot be told apart here; no thread or effect exists, so the human may choose another sandbox and start the same assignment again");
        return action;
    }
    action["reason"] = json!(if relaunched {
        "no provider thread and no observed effect exists; this assignment already used its one automatic relaunch and failed the same way, so repeating this route automatically is not safe; a human decides whether to launch it again"
    } else {
        "no provider thread and no observed effect exists, so this assignment starts again with its recorded launch parameters"
    });
    action
}

fn action(loaded: &Loaded, work: &str, kind: &str, safe: bool, reason: Option<&str>) -> Value {
    let mut value = json!({"type": kind, "safe": safe});
    if safe {
        let route = crate::emitted::Route::new(["work", "act", work, "--resume"])
            .config(&loaded.path)
            .within(2048);
        value["command"] = route.argv_value().clone();
        value["sameConfigRequired"] = json!(route.needs_config());
        value["sameExecutableRequired"] = json!(route.needs_executable());
    }
    if let Some(reason) = reason {
        value["reason"] = json!(reason);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::{diagnostic_projection, turn_projection};
    use serde_json::json;

    #[test]
    fn legacy_observation_has_explicit_unknown_diagnostic() {
        assert_eq!(
            diagnostic_projection(&json!({"turn": "completed"})),
            json!({"status": "unknown"})
        );
    }

    #[test]
    fn hostile_diagnostic_values_are_not_echoed() {
        let hostile = json!({
            "diagnostic": {
                "status": "observed",
                "codes": ["turn_failed", "private-message"],
                "stdoutBytes": 12,
                "stderrBytes": 24,
                "message": "private body",
                "path": "/private/path",
            }
        });
        assert_eq!(
            diagnostic_projection(&hostile),
            json!({"status": "unknown"})
        );
    }

    #[test]
    fn oversized_diagnostic_is_unknown_and_bounded() {
        let oversized = json!({
            "diagnostic": {
                "status": "observed",
                "codes": [
                    "no_stdout", "stderr_nonempty", "turn_failed", "provider_error", "no_stdout",
                    "git_precondition", "host_permission_denied"
                ],
                "stdoutBytes": 1_048_577,
                "stderrBytes": 0,
            }
        });
        assert_eq!(
            diagnostic_projection(&oversized),
            json!({"status": "unknown"})
        );
    }

    #[test]
    fn legacy_provider_status_is_not_echoed() {
        assert_eq!(
            turn_projection(&json!({"turn": "private-message"})),
            "unknown"
        );
    }
}
