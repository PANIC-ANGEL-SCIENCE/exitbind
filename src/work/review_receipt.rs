// Opens original check receipts for the currently assigned reviewer.
// Refuses stale references before revealing bytes; see `src/run/review_receipt.rs`.
use super::{details, next_from, resolve};
use crate::{
    config::Loaded,
    emitted::Route,
    evidence::hash,
    run::{review_receipt, RunSnapshot},
};
use serde_json::{json, Value};

const PREFIX: &str = "ref:review-receipt:v1:";
const UNAVAILABLE: &str =
    "reviewer receipt reference is unavailable for the current recipient and binding";

/// Recipient names are verified at the existing host boundary. A CLI option
/// is an assertion by that caller; the opaque reference grants no OS access.
pub(crate) fn scope(
    loaded: &Loaded,
    work: &str,
    snapshot: &RunSnapshot,
) -> Result<(String, String, String), String> {
    details::ensure_current_config(loaded)?;
    let next = next_from(loaded, work, snapshot)?;
    if next["action"] != "spawn" || next["role"] != "reviewer" {
        return Err(UNAVAILABLE.into());
    }
    let recipient = next["agent"].as_str().ok_or(UNAVAILABLE)?.to_owned();
    let assignment = next["assignment"].as_str().ok_or(UNAVAILABLE)?.to_owned();
    let binding = next["current"]["binding"]
        .as_str()
        .ok_or(UNAVAILABLE)?
        .to_owned();
    Ok((recipient, assignment, binding))
}

pub(super) fn is_reference(reference: &str) -> bool {
    reference.starts_with(PREFIX)
}

fn reference(expected: &Value) -> String {
    format!("{PREFIX}{}", hash::value(expected))
}

pub(super) fn projection(
    loaded: &Loaded,
    work: &str,
    snapshot: &RunSnapshot,
    next: &Value,
    binding: &str,
) -> Result<Option<Value>, String> {
    if next["action"] != "spawn" || next["role"] != "reviewer" {
        return Ok(None);
    }
    let (Some(recipient), Some(assignment)) = (next["agent"].as_str(), next["assignment"].as_str())
    else {
        return Ok(None);
    };
    let selections = review_receipt::selections(snapshot.state(), snapshot.events())?;
    let entries = selections
        .iter()
        .flatten()
        .map(|event| {
            let expected = review_receipt::expected(event, recipient, assignment, binding);
            let reference = reference(&expected);
            let mut open = Route::new([
                "work",
                "expand",
                work,
                &reference,
                "--recipient",
                recipient,
                "--json",
            ])
            .config(&loaded.path)
            .within(1024)
            .command_json();
            crate::emitted::complete_known(&mut open, &loaded.path);
            open["readOnly"] = json!(true);
            json!({"expected": expected, "open": open, "result": event["result"],
            "inputsSha256": event["inputsSha256"], "subjectSha256": event["subjectSha256"]})
        })
        .collect::<Vec<_>>();
    if selections.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({
        "version": 1,
        "requiredForApproval": true,
        "unavailable": selections.len() - entries.len(),
        "receipts": entries,
        "returnInput": "Open each receipt through the authorized host. Decode contentHex, verify bytes and sha256, and match executionSha256 and the binding to expected. Return JSON on stdin with reviewReceipts in the supplied order. Each entry is expected plus possessionSha256, computed over UTF-8 exitbind-review-receipt-v1, LF, binding, LF, executionSha256, LF, then the original bytes.",
    })))
}

pub(crate) fn open(
    loaded: &Loaded,
    work: &str,
    locator: &str,
    recipient: &str,
) -> Result<Value, String> {
    let ledger = resolve(loaded, work)?;
    let snapshot = RunSnapshot::capture(loaded, &ledger)?;
    let (assigned, assignment, binding) = scope(loaded, work, &snapshot)?;
    if recipient != assigned {
        return Err(UNAVAILABLE.into());
    }
    let selected = review_receipt::selections(snapshot.state(), snapshot.events())?;
    let (event, expected) = selected
        .into_iter()
        .flatten()
        .find_map(|event| {
            let expected = review_receipt::expected(event, &assigned, &assignment, &binding);
            (reference(&expected) == locator).then_some((event, expected))
        })
        .ok_or(UNAVAILABLE)?;
    let bytes = review_receipt::bytes(loaded, event)?;
    let fresh = RunSnapshot::capture(loaded, &ledger)?;
    if scope(loaded, work, &fresh)? != (assigned, assignment, binding) {
        return Err(UNAVAILABLE.into());
    }
    Ok(
        json!({"kind": "check_review_receipt", "readOnly": true, "encoding": "hex",
        "expected": expected, "contentHex": super::text_page::hex(&bytes)}),
    )
}

/// Deliver the same originals when the Lead selects the configured native host.
pub(super) fn attach_originals(
    loaded: &Loaded,
    work: &str,
    recipient: &str,
    delivery: &mut Value,
) -> Result<(), String> {
    if delivery["unavailable"] != 0 {
        return Err("selected checker receipt is unavailable for native delivery".into());
    }
    let entries = delivery["receipts"]
        .as_array_mut()
        .filter(|entries| !entries.is_empty())
        .ok_or("native reviewer has no selected checker receipt")?;
    for entry in entries {
        let opened = open(loaded, work, &reference(&entry["expected"]), recipient)?;
        if opened["expected"] != entry["expected"] {
            return Err(UNAVAILABLE.into());
        }
        entry["contentHex"] = opened["contentHex"].clone();
        entry["encoding"] = opened["encoding"].clone();
        entry
            .as_object_mut()
            .expect("checked receipt entry")
            .remove("open");
    }
    delivery
        .as_object_mut()
        .expect("checked receipt delivery")
        .remove("returnInput");
    Ok(())
}
