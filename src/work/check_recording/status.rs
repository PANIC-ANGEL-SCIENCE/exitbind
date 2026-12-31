// Reads a check observation by admission identity.
// Never launches, advances or repairs Work; see `src/run/check_observation.rs`.
//! Read-only discovery and verification of one recorded check observation.
//! Later pending checks and continuation repair do not participate in lookup.

use super::{resolve, Loaded};
use crate::{
    emitted::Route,
    run::{self, RunSnapshot},
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(super) fn route(loaded: &Loaded, work: &str, event: Option<&str>) -> crate::emitted::Bounded {
    let mut route = Route::new(["work", "check-status", work, "--json"]);
    if let Some(event) = event {
        route = route.option_value("--event", event);
    }
    route.config(&loaded.path).within(4096)
}

pub(crate) fn read(
    loaded: &Loaded,
    work: &str,
    selected: Option<&str>,
    wait_ms: u64,
) -> Result<Value, String> {
    if let Some(event) = selected {
        if event.len() != 64
            || !event
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(
                "An observation selector must be a lowercase SHA-256 admission digest".into(),
            );
        }
    }
    let ledger = resolve(loaded, work)?;
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    let mut selected = selected.map(str::to_owned);
    loop {
        let value = inspect(loaded, work, &ledger, selected.as_deref())?;
        if selected.is_none() {
            selected = value["observationEventSha256"].as_str().map(str::to_owned);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero()
            || !matches!(value["state"].as_str(), Some("running" | "not_observed"))
        {
            return Ok(crate::producer::observed(value));
        }
        std::thread::sleep(remaining.min(Duration::from_millis(200)));
    }
}

fn inspect(
    loaded: &Loaded,
    work: &str,
    ledger: &str,
    selected: Option<&str>,
) -> Result<Value, String> {
    let (_, events, source) = run::ledger::load(loaded, ledger)?;
    if let Some(view) = run::remote_check::status(loaded, work, ledger, &events, &source, selected)?
    {
        return Ok(view);
    }
    let admission = events.iter().rev().find(|event| {
        event["action"] == "check_observation"
            && selected.map_or(true, |id| event["eventSha256"].as_str() == Some(id))
    });
    let Some(admission) = admission else {
        let state = if selected.is_some() {
            "not_found"
        } else {
            "not_observed"
        };
        let next = detail(loaded, work);
        return Ok(json!({
            "work":work, "state":state, "canonicalResult":false, "readOnly":true,
            "meaning":"No matching admission is visible. Inspect the original launcher and current Work before considering any new check.",
            "nextAction":next.command_json(),
        }));
    };
    let id = admission["eventSha256"]
        .as_str()
        .ok_or("The observation admission has no identity")?;
    let mut view = json!({
        "work":work, "observationEventSha256":id, "readOnly":true,
        "timeoutMs":admission["observation"]["timeoutMs"],
        "admittedAt":admission["timestamp"],
        "requirementId":admission["observation"]["binding"]["requirementId"],
    });
    let (state, meaning, next) = if let Some(check) = events
        .iter()
        .find(|event| event["action"] == "check" && event["observationEventSha256"] == id)
    {
        view["verdict"] = check["result"].clone();
        view["durationMs"] = check["durationMs"].clone();
        view["checkEventSha256"] = check["eventSha256"].clone();
        let verification = RunSnapshot::from_events(loaded, &events, &source)
            .and_then(|snapshot| {
                run::check_observation::verify_lookup(loaded, ledger, &snapshot, admission, check)
            })
            .unwrap_or("stale");
        match verification {
            "verified" => {
                view["receipt"] = json!({
                    "work":work,"observationEventSha256":id,
                    "checkEventSha256":check["eventSha256"],"verified":true,
                });
                (
                    "completed",
                    "Verified the original recorded verdict and both retained streams.",
                    detail(loaded, work),
                )
            }
            "missing_proof" => (
                "missing_proof",
                "The ledger records a verdict but its original capture could not be verified.",
                detail(loaded, work),
            ),
            _ => (
                "stale",
                "The recorded verdict is historical at this reader or Work binding.",
                detail(loaded, work),
            ),
        }
    } else if let Some(failure) = events.iter().rev().find(|event| {
        event["observation"]["admissionEventSha256"] == id
            && matches!(
                event["action"].as_str(),
                Some(
                    "check_observation_failed"
                        | "check_observation_recovered"
                        | "check_observation_caller_lost"
                )
            )
    }) {
        let facts = &failure["observation"]["facts"];
        view["failureEventSha256"] = failure["eventSha256"].clone();
        view["termination"] = facts
            .get("termination")
            .cloned()
            .unwrap_or_else(|| json!("unknown"));
        if facts["termination"] != "ended" {
            (
                "unknown",
                "The end of execution remains unproved.",
                detail(loaded, work),
            )
        } else if facts["deadlineExceeded"] == true {
            (
                "timed_out",
                "The original checker deadline was reached with no passing result.",
                detail(loaded, work),
            )
        } else {
            (
                "failed_observation",
                "The observation ended without a verified checker result.",
                detail(loaded, work),
            )
        }
    } else if recorder_running(admission) {
        (
            "running",
            "The original recorder is still active.",
            route(loaded, work, Some(id)),
        )
    } else {
        ("unknown", "There is an admission and no verified result. Inspect the original recorder and its Work.",
            detail(loaded, work))
    };
    view["state"] = json!(state);
    view["meaning"] = json!(meaning);
    view["nextAction"] = next.command_json();
    Ok(view)
}

fn detail(loaded: &Loaded, work: &str) -> crate::emitted::Bounded {
    Route::new(["work", "detail", work, "--view", "action", "--json"])
        .config(&loaded.path)
        .within(4096)
}

#[cfg(target_os = "linux")]
fn recorder_running(admission: &Value) -> bool {
    let observer = &admission["observation"]["observer"];
    if !run::observer_context::matching(&observer["context"], &run::observer_context::current()) {
        return false;
    }
    let Some(pid) = observer["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return false;
    };
    let Some(start) = observer["startTimeTicks"]
        .as_u64()
        .filter(|&start| start > 0)
    else {
        return false;
    };
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let Some((_, fields)) = stat.rsplit_once(") ") else {
        return false;
    };
    // Both facts come from the same PID observation. An exited recorder can
    // retain its start marker until its parent reaps it.
    let mut fields = fields.split_whitespace();
    matches!(fields.next(), Some(state) if !matches!(state, "Z" | "X" | "x"))
        && fields.nth(18).and_then(|ticks| ticks.parse::<u64>().ok()) == Some(start)
}

#[cfg(not(target_os = "linux"))]
fn recorder_running(_: &Value) -> bool {
    false
}
