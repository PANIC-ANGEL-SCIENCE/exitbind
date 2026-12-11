// Validates native role results and projects bounded observations.
// Refuses unsupported Codex roles; see `src/work/native_action.rs`.
//! Native role schemas, verdict validation, and bounded observation projection.

use crate::host::codex_exec::{CoverageGap, DiagnosticStatus, Observation, Request};
use serde_json::{json, Value};
use std::sync::OnceLock;

pub(super) const TEXT_GUIDANCE: &str = "The summary and reason must be single-line text: no newline, carriage return, tab, or other control characters. The summary must be nonempty. Each field is limited to 8192 UTF-8 bytes, not characters. Keep multiline evidence in its original artifact and use the supplied evidence references where required. Do not rewrite retained evidence to make a result valid.";
pub(super) const MAX_TEXT_BYTES: usize = 8192;

/// Share the exact outcome/reason relation with the selected host guidance.
pub(super) fn reviewer_reasons(outcome: &str) -> Option<&'static [&'static str]> {
    match outcome {
        "approved" => Some(&[""]),
        "rework" => Some(&["review_finding"]),
        "blocked" => Some(&["blocked"]),
        "unavailable" => Some(crate::run::state::FALLBACK_REASONS),
        _ => None,
    }
}

pub(super) fn role_schema(role: &str) -> Result<&'static str, String> {
    static WORKER: OnceLock<String> = OnceLock::new();
    static REVIEWER: OnceLock<String> = OnceLock::new();
    static ADVISER: OnceLock<String> = OnceLock::new();
    let schema = match role {
        "worker" => WORKER.get_or_init(|| schema_text("worker")),
        "reviewer" => REVIEWER.get_or_init(|| schema_text("reviewer")),
        "adviser" => ADVISER.get_or_init(|| schema_text("adviser")),
        _ => return Err("native Codex action has an unsupported role".into()),
    };
    Ok(schema.as_str())
}

pub(super) fn require_review_receipts(schema: &mut Value) {
    schema["required"]
        .as_array_mut()
        .expect("native role schema has required fields")
        .push(json!("reviewReceipts"));
    schema["properties"]["reviewReceipts"] = json!({
        "type": "array",
        "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["checkEventSha256", "executionSha256", "recipient", "assignment",
                "binding", "bytes", "sha256", "possessionSha256"],
            "properties": {
                "checkEventSha256": {"type": "string"},
                "executionSha256": {"type": "string"},
                "recipient": {"type": "string"},
                "assignment": {"type": "string"},
                "binding": {"type": "string"},
                "bytes": {"type": "integer"},
                "sha256": {"type": "string"},
                "possessionSha256": {"type": "string"}
            }
        }
    });
}

fn schema_text(role: &str) -> String {
    crate::kernel::result_contract::native_schema_text(role)
        .expect("known native role must have a schema")
}

pub(super) fn allowed_outcome<'a>(role: &str, outcome: &'a str) -> Result<&'a str, String> {
    if !crate::kernel::result_contract::Role::parse(role)
        .is_some_and(|role| role != crate::kernel::result_contract::Role::Lead)
    {
        return Err(format!("native {role} result has an invalid outcome"));
    }
    crate::kernel::result_contract::validate(role, outcome)
        .map(|_| outcome)
        .map_err(|_| format!("native {role} result has an invalid outcome"))
}

pub(super) fn validate_final_result<'a>(role: &str, result: &'a Value) -> Result<&'a str, String> {
    validate_final_result_for_delivery(role, result, None)
}

pub(super) fn validate_final_result_for_delivery<'a>(
    role: &str,
    result: &'a Value,
    review_receipts: Option<&Value>,
) -> Result<&'a str, String> {
    let object = result
        .as_object()
        .ok_or_else(|| format!("native {role} result must be an object"))?;
    if object.keys().any(|key| {
        !(matches!(key.as_str(), "outcome" | "summary" | "reason")
            || (role == "reviewer"
                && (key == "evidenceReferences"
                    || (review_receipts.is_some() && key == "reviewReceipts"))))
    }) {
        return Err(format!("native {role} result contains an undeclared field"));
    }
    if role == "reviewer" {
        let references = object
            .get("evidenceReferences")
            .and_then(Value::as_array)
            .filter(|references| !references.is_empty() && references.len() <= 8)
            .ok_or("native reviewer result needs bounded evidenceReferences")?;
        let mut seen = Vec::new();
        for reference in references {
            let reference = reference
                .as_str()
                .filter(|reference| reference.len() >= 6 && reference.len() <= 80)
                .ok_or("native reviewer evidence reference is invalid")?;
            if !reference.starts_with("ref:")
                || !reference
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"ref:._:-".contains(&byte))
            {
                return Err("native reviewer evidence reference is invalid".into());
            }
            if seen.contains(&reference) {
                return Err("native reviewer evidence references must be unique".into());
            }
            seen.push(reference);
        }
    }
    let summary = object
        .get("summary")
        .and_then(Value::as_str)
        .filter(|summary| !summary.is_empty() && summary.len() <= MAX_TEXT_BYTES)
        .ok_or_else(|| format!("native {role} result has no bounded summary"))?;
    if summary.chars().any(char::is_control) {
        return Err(format!(
            "native {role} result summary contains control text"
        ));
    }
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .filter(|reason| reason.len() <= MAX_TEXT_BYTES)
        .ok_or_else(|| format!("native {role} result has no bounded reason"))?;
    if reason.chars().any(char::is_control) {
        return Err(format!("native {role} result reason contains control text"));
    }
    if role == "reviewer" {
        let valid = object["outcome"]
            .as_str()
            .and_then(reviewer_reasons)
            .is_some_and(|allowed| allowed.contains(&reason));
        if !valid {
            return Err("native reviewer reason does not match its outcome".into());
        }
    }
    let outcome = allowed_outcome(role, object["outcome"].as_str().unwrap_or(""))?;
    if let Some(receipts) = review_receipts {
        let proofs = result["reviewReceipts"]
            .as_array()
            .ok_or("native receipt-backed reviewer result needs reviewReceipts")?;
        if outcome == "approved" {
            let entries = receipts["receipts"]
                .as_array()
                .filter(|entries| !entries.is_empty() && entries.len() == proofs.len())
                .ok_or("approval must include each selected checker receipt proof")?;
            for (entry, proof) in entries.iter().zip(proofs) {
                let original = entry["contentHex"]
                    .as_str()
                    .and_then(|hex| super::hex_decode(hex).ok())
                    .ok_or("native reviewer receipt bytes are unavailable")?;
                crate::run::review_receipt::validate_proof(
                    entry["expected"].clone(),
                    &original,
                    proof,
                )?;
            }
        } else if !proofs.is_empty() {
            return Err(
                "a native reviewer diagnostic must use an empty reviewReceipts array".into(),
            );
        }
    }
    Ok(outcome)
}

pub(super) fn projected_result(
    role: &str,
    final_result: &Value,
    observation: &Value,
) -> Result<Value, String> {
    let outcome = allowed_outcome(role, final_result["outcome"].as_str().unwrap_or(""))?;
    let mut result = final_result.clone();
    result["outcome"] = json!(outcome);
    result["nativeObservation"] = observation.clone();
    Ok(result)
}

pub(super) fn projection(observation: &Observation) -> Value {
    json!({
        "ephemeral": observation.ephemeral,
        "process": {
            "code": observation.process.code,
            "signal": observation.process.signal,
            "success": observation.process.success,
            "timedOut": observation.process.timed_out,
        },
        "turn": observation.turn.as_str(),
        "commands": observation.command_outcomes.iter().map(|command| json!({
            "status": command.status,
            "exitCode": command.exit_code,
            "outputBytes": command.output_bytes,
            "invocationSha256": command.invocation_sha256,
            "hostItemId": command.host_item_id,
        })).collect::<Vec<_>>(),
        "unobservedItemCount": observation.unobserved_item_count,
        "usage": observation.usage.as_ref().map(|usage| json!({
            "source": usage.source,
            "inputTokens": usage.input_tokens,
            "cachedInputTokens": usage.cached_input_tokens,
            "outputTokens": usage.output_tokens,
        })),
        "outcomeAccount": crate::host::codex_exec::usage_account(observation),
        "threadId": observation.thread_id,
        "diagnostic": diagnostic_projection(observation),
        "coverageGaps": observation.coverage_gap.iter().map(CoverageGap::as_str).collect::<Vec<_>>(),
        "interrupted": observation.interrupted,
    })
}

fn diagnostic_projection(observation: &Observation) -> Value {
    let diagnostic = &observation.diagnostic;
    json!({
        "status": match diagnostic.status {
            DiagnosticStatus::Observed => "observed",
        },
        "codes": diagnostic.codes.iter().map(|code| code.as_str()).collect::<Vec<_>>(),
        "stdoutBytes": diagnostic.stdout_bytes,
        "stderrBytes": diagnostic.stderr_bytes,
    })
}

pub(super) fn request_projection(request: &Request) -> Value {
    json!({
        "executable": request.executable,
        "model": request.model,
        "reasoningEffort": request.effort,
        "sandbox": request.sandbox,
        "timeoutMs": request.timeout.as_millis() as u64,
        "persistSession": request.persist_session,
        "resumed": request.resume_thread_id.is_some(),
        "controlledEffects": request.controlled_tool.is_some(),
        "controlledSession": request.controlled_tool.as_ref().map(|tool| &tool.session),
    })
}

pub(super) fn bounded_json(value: &Value, limit: usize, label: &str) -> Result<String, String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    if text.len() > limit {
        return Err(format!("{label} exceeds its bound"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_text_rejects_controls_without_normalizing_evidence() {
        for control in ['\n', '\r', '\t', '\0', '\u{0085}'] {
            for field in ["summary", "reason"] {
                let mut result =
                    json!({"outcome":"completed", "summary":"valid line", "reason":""});
                result[field] = json!(format!("first{control}second"));
                let retained = result.clone();
                assert!(validate_final_result("worker", &result)
                    .unwrap_err()
                    .contains("control text"));
                assert_eq!(result, retained);
            }
        }
    }

    #[test]
    fn result_text_bounds_count_utf8_bytes() {
        let mut result = json!({"outcome":"completed", "summary":"é".repeat(4096), "reason":""});
        assert_eq!(
            validate_final_result("worker", &result).unwrap(),
            "completed"
        );
        result["summary"] = json!("é".repeat(4097));
        assert!(validate_final_result("worker", &result)
            .unwrap_err()
            .contains("bounded summary"));
        result["summary"] = json!("valid short line");
        result["reason"] = json!("é".repeat(4097));
        assert!(validate_final_result("worker", &result)
            .unwrap_err()
            .contains("bounded reason"));
    }
}
