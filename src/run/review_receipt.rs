// Selects original checker receipts and validates approval against them.
// Refuses a different execution or missing bytes; see `src/work/review_receipt.rs`.
use crate::{config::Loaded, evidence::hash};
use serde_json::{json, Value};

pub(crate) const MAX_RECEIPT_BYTES: u64 = 4096;

fn chosen_bindings(events: &[Value]) -> impl Iterator<Item = &Value> {
    events.iter().filter_map(|event| {
        let binding = &event["observation"]["binding"];
        (event["action"] == "check_observation" && binding["reviewReceipt"] == true)
            .then_some(binding)
    })
}

fn matches_target(binding: &Value, target: &str, requirement: Option<&str>) -> bool {
    binding["targetEventSha256"] == target && binding["requirementId"].as_str() == requirement
}

pub(super) fn chosen(events: &[Value], target: &str, requirement: Option<&str>) -> bool {
    chosen_bindings(events).any(|binding| matches_target(binding, target, requirement))
}

/// Use the same current targets that govern the exit decision. The selected
/// event owns the expected digest; a review artifact never selects it.
pub(crate) fn selections<'a>(
    state: &'a Value,
    events: &[Value],
) -> Result<Vec<Option<&'a Value>>, String> {
    let chosen: Vec<_> = chosen_bindings(events).collect();
    if chosen.is_empty() {
        return Ok(Vec::new());
    }
    let checks = state["checks"]
        .as_array()
        .ok_or("run state checks are unavailable")?;
    let assessment = crate::run_exit::assess(state)?;
    Ok(assessment
        .targets
        .iter()
        .filter(|target| {
            chosen.iter().any(|binding| {
                matches_target(
                    binding,
                    &target.target_event_sha256,
                    target.requirement_id.as_deref(),
                )
            })
        })
        .map(|target| {
            let current = target.check_event_sha256.as_deref()?;
            checks.iter().find(|event| {
                event["eventSha256"] == current
                    && event["reviewReceipt"] == true
                    && target.status == crate::run_exit::CheckTargetStatus::Passed
            })
        })
        .collect())
}

pub(crate) fn bytes(loaded: &Loaded, event: &Value) -> Result<Vec<u8>, String> {
    let length = event["stdout"]["bytes"].as_u64().unwrap_or_default();
    if !(1..=MAX_RECEIPT_BYTES).contains(&length) {
        return Err("selected checker receipt is empty, unavailable, or exceeds 4096 bytes".into());
    }
    let (_, bytes) = super::artifact::read_window(
        loaded,
        &event["stdout"],
        "selected checker receipt",
        0,
        length as usize,
    )?;
    if bytes.len() != length as usize {
        return Err("selected checker receipt bytes are incomplete".into());
    }
    Ok(bytes)
}

pub(crate) fn expected(event: &Value, recipient: &str, assignment: &str, binding: &str) -> Value {
    json!({
        "checkEventSha256": event["eventSha256"],
        "executionSha256": event["observationEventSha256"],
        "recipient": recipient,
        "assignment": assignment,
        "binding": binding,
        "bytes": event["stdout"]["bytes"],
        "sha256": event["stdout"]["sha256"],
    })
}

pub(crate) fn possession(binding: &str, execution: &str, bytes: &[u8]) -> String {
    let mut input = format!("exitbind-review-receipt-v1\n{binding}\n{execution}\n").into_bytes();
    input.extend_from_slice(bytes);
    hash::bytes(&input)
}

pub(crate) fn validate_proof(
    mut expected: Value,
    original: &[u8],
    proof: &Value,
) -> Result<(), String> {
    let binding = expected["binding"]
        .as_str()
        .ok_or("selected checker receipt has no binding")?;
    let execution = expected["executionSha256"]
        .as_str()
        .ok_or("selected checker receipt has no execution")?;
    expected["possessionSha256"] = json!(possession(binding, execution, original));
    if *proof != expected {
        return Err("approval receipt differs from the exact current reviewer assignment or check execution".into());
    }
    Ok(())
}

pub(super) fn validate_approval(
    loaded: &Loaded,
    state: &Value,
    events: &[Value],
    source: &str,
    work: Option<&str>,
    assignment: &Value,
    artifact: &Value,
) -> Result<(), String> {
    if state["reviewPolicy"]["decision"] == "omitted" {
        return Ok(());
    }
    let selections = selections(state, events)?;
    if selections.is_empty() {
        return Ok(());
    }
    let assessment = crate::run_exit::assess(state)?;
    if assessment.is_blocked() || selections.iter().any(Option::is_none) {
        return Err(
            "approval requires the selected receipt from the exact current passing check".into(),
        );
    }
    let work = work.ok_or("reviewer receipt requires the original Work")?;
    let snapshot = super::RunSnapshot::from_events(loaded, events, source)?;
    let (recipient, handle, binding) = crate::work::review_receipt::scope(loaded, work, &snapshot)?;
    if assignment["agent"] != recipient {
        return Err("selected checker receipt belongs to a different reviewer".into());
    }
    let (_, bytes) =
        super::artifact::read_window(loaded, artifact, "review verdict", 0, 32 * 1024 + 1)?;
    if bytes.len() > 32 * 1024 {
        return Err("receipt-backed review verdict exceeds 32768 bytes".into());
    }
    let result: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "receipt-backed approval requires a JSON result on stdin")?;
    let proofs = result["reviewReceipts"]
        .as_array()
        .filter(|proofs| proofs.len() == selections.len())
        .ok_or("approval must include each selected checker receipt proof")?;
    for (check, proof) in selections.into_iter().flatten().zip(proofs) {
        validate_proof(
            expected(check, &recipient, &handle, &binding),
            &self::bytes(loaded, check)?,
            proof,
        )?;
    }
    Ok(())
}
