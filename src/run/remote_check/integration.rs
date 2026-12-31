// Admits and commits delegated evidence on the original Work ledger.
// A remote observer cannot mutate this ledger; see `src/run/remote_check.rs`.
//! One origin-side admission and at most one verified terminal result.

use super::{protocol::*, *};
use crate::run::{self, ledger, state};
use crate::work::check_recording::delegated::{refusal, Refusal};
use crate::{evidence::hash, session_goal::requirements::CheckerInput};
use serde_json::{json, Value};

pub(crate) const ADMITTED: &str = "check_delegation_admitted";
pub(crate) const FAILED: &str = "check_delegation_failed";
pub(crate) const FIELD: &str = "remoteReceipt";

pub(crate) fn admit(
    loaded: &Loaded,
    work: &str,
    origin: &str,
    observer: &str,
    timeout: u64,
    authorize: impl Fn(&str, &str, u64) -> Result<Authorization, String>,
) -> Result<Value, String> {
    if !cfg!(target_os = "linux") {
        return Err("Delegated check admission requires Linux".into());
    }
    let run = crate::work::resolve(loaded, work)?;
    let path = ledger::ledger_path(&loaded.state_root, &run, false)?;
    ledger::with_lock(&path, || {
        fence_path(loaded, &path)?;
        let (_, events, source) = ledger::load_at(loaded, &path)?;
        let snapshot = run::RunSnapshot::from_events(loaded, &events, &source)?;
        let state = snapshot.state();
        let policy = run::active_check_policy(state, None)?;
        let (checker, goal) = CheckerInput::delegated_goal(loaded, work, &policy.command)?;
        if let Some(admission) = events.iter().find(|event| event["action"] == ADMITTED) {
            let (request, payload) = admission_request(admission)?;
            if request.origin.site != origin
                || request.observer.site != observer
                || request.timeout_ms != timeout
            {
                return Err("A different delegation already owns this Work".into());
            }
            return Ok(
                json!({"state":"already_admitted", "eventSha256":admission["eventSha256"], "payload":payload}),
            );
        }
        current(loaded, state, &events)?;
        let status = snapshot.status_view()?;
        let target = status["checks"]["targets"]
            .as_array()
            .and_then(|targets| {
                targets.iter().find(|target| {
                    target["requirementId"].is_null() && target["status"] == "missing"
                })
            })
            .and_then(|target| target["targetEventSha256"].as_str())
            .ok_or("No full checker is pending on the original Work")?;
        let caller = loaded
            .lead()
            .ok_or("A configured Lead is required for delegation")?;
        let at = now()?;
        let Authorization {
            origin,
            observer,
            expires_unix_ms,
            requirements_sha256,
        } = authorize(caller, &policy.command_sha256, at)?;
        if !origin.matches_local(loaded) {
            return Err("Delegation origin does not match this registered installation".into());
        }
        let head = events.last().ok_or("Original Work has no ledger head")?;
        let request = Request {
            protocol: PROTOCOL,
            origin,
            observer,
            project: loaded.project_id.clone(),
            caller: caller.to_owned(),
            work: work.to_owned(),
            run_id: string(state, "runId")?,
            attempt: state["attempt"]
                .as_u64()
                .ok_or("Work attempt is unavailable")?,
            head: string(head, "eventSha256")?,
            target: target.to_owned(),
            subject: string(&state["subject"], "sha256")?,
            inputs: string(state, "inputsSha256")?,
            goal,
            checker,
            command: policy.command,
            command_sha256: policy.command_sha256,
            policy_sha256: hash::value(&state["checkPolicy"]),
            requirements_sha256,
            admitted_unix_ms: at,
            timeout_ms: timeout,
            deadline_unix_ms: at
                .checked_add(timeout)
                .ok_or("Delegated deadline is out of range")?,
            expires_unix_ms,
        };
        if !request.validate() {
            return Err("The registered sites or Work cannot bind this delegation".into());
        }
        let payload = canonical(&request)?;
        let observed_inputs = run::inputs::fingerprint(loaded)?;
        if request.inputs != observed_inputs {
            return Err(refusal(
                loaded,
                Some(work),
                Refusal::Inputs,
                Some(&request.inputs),
                Some(&observed_inputs),
            ));
        }
        let observed_goal = CheckerInput::delegated_goal(loaded, work, &request.command)?.1;
        if request.goal != observed_goal {
            return Err(refusal(
                loaded,
                Some(work),
                Refusal::WorkBinding,
                Some(&request.goal.event_sha256),
                Some(&observed_goal.event_sha256),
            ));
        }
        let event =
            run::check_observation::event(state, head, ADMITTED, json!({"payload":payload}))?;
        append(&path, &events, &source, &event)?;
        Ok(json!({"state":"admitted","eventSha256":event["eventSha256"],"payload":payload}))
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn import(
    loaded: &Loaded,
    work: &str,
    authorize: impl Fn(&Request, u64) -> Result<(), String>,
) -> Result<Value, String> {
    let transfer: Transfer = read_input(TRANSFER_BYTES)?;
    let receipt: Receipt = parse_payload(&transfer.payload)?;
    let stdout = decode(&transfer.stdout)?;
    let stderr = decode(&transfer.stderr)?;
    verify_streams(&receipt, &stdout, &stderr)?;
    let run = crate::work::resolve(loaded, work)?;
    let path = ledger::ledger_path(&loaded.state_root, &run, false)?;
    ledger::with_lock(&path, || {
        fence_path(loaded, &path)?;
        let (_, events, source) = ledger::load_at(loaded, &path)?;
        let admission = events
            .iter()
            .find(|event| event["action"] == ADMITTED)
            .ok_or("Original Work has no delegated admission")?;
        let (request, request_text) = admission_request(admission)?;
        let proof = json!({"request":request_text,"payload":transfer.payload,"signature":transfer.signature});
        verify_proof(&request, request_text, &receipt, &proof)?;
        if let Some(event) = result(&events, admission) {
            if retained_proof(event) != Some(&proof) {
                return Err("Conflicting authenticated receipt for this delegation".into());
            }
            return Ok(json!({"state":"already_committed","eventSha256":event["eventSha256"]}));
        }
        let snapshot = run::RunSnapshot::from_events(loaded, &events, &source)?;
        let state = snapshot.state();
        current(loaded, state, &events)?;
        let confirm = || -> Result<(), String> {
            let time = now()?;
            if time >= request.expires_unix_ms
                || receipt.finished_unix_ms > time
                || !request.origin.matches_local(loaded)
            {
                return Err("Delegated receipt is outside its authority or origin validity".into());
            }
            authorize(&request, time)?;
            let observed_inputs = run::inputs::fingerprint(loaded)?;
            if request.inputs != observed_inputs || state["inputsSha256"] != request.inputs {
                return Err(refusal(
                    loaded,
                    Some(work),
                    Refusal::Inputs,
                    Some(&request.inputs),
                    Some(&observed_inputs),
                ));
            }
            let (observed_checker, observed_goal) =
                CheckerInput::delegated_goal(loaded, work, &request.command)?;
            if request.checker != observed_checker {
                return Err(refusal(
                    loaded,
                    Some(work),
                    Refusal::Checker,
                    Some(&request.checker.sha256),
                    Some(&observed_checker.sha256),
                ));
            }
            if request.work != work
                || request.goal != observed_goal
                || snapshot.events().last().map(|head| &head["eventSha256"])
                    != Some(&admission["eventSha256"])
            {
                return Err(refusal(
                    loaded,
                    Some(work),
                    Refusal::WorkBinding,
                    Some(&request.goal.event_sha256),
                    Some(&observed_goal.event_sha256),
                ));
            }
            Ok(())
        };
        confirm()?;
        let head = events.last().ok_or("Original Work has no ledger head")?;
        let event = if let Verdict::Completed { process, .. } = &receipt.verdict {
            let log_id = hash::text(request_text);
            let directory = namespace();
            let stdout = retained_stream(loaded, &directory, &log_id, "stdout", &stdout)?;
            let stderr = retained_stream(loaded, &directory, &log_id, "stderr", &stderr)?;
            state::make_event(json!({
                "version":8,"kind":"run","producer":admission["producer"],"action":"check",
                "runId":request.run_id,"targetEventSha256":request.target,
                "checkCommand":request.command,"checkCommandSha256":request.command_sha256,
                "origin":state["checkPolicy"]["origin"],"acquisition":"observed","result":process,
                "subjectSha256":request.subject,"inputsSha256":request.inputs,
                "configSha256":request.origin.config_sha256,"durationMs":receipt.duration_ms,
                "observationEventSha256":admission["eventSha256"],
                "remoteReceipt":proof,"stdout":stdout,"stderr":stderr,
                "previousEventSha256":head["eventSha256"],"timestamp":run::nondecreasing(&head["timestamp"])?
            }))
        } else {
            run::check_observation::event(
                state,
                head,
                FAILED,
                json!({"admissionEventSha256":admission["eventSha256"],"remoteReceipt":proof}),
            )?
        };
        confirm()?;
        append(&path, &events, &source, &event)?;
        Ok(
            json!({"state":"committed","eventSha256":event["eventSha256"],"verdict":receipt.verdict}),
        )
    })
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn import(
    _: &Loaded,
    _: &str,
    _: impl Fn(&Request, u64) -> Result<(), String>,
) -> Result<Value, String> {
    Err("Delegated check import requires Linux".into())
}

pub(crate) fn status(
    loaded: &Loaded,
    work: &str,
    ledger_name: &str,
    events: &[Value],
    source: &str,
    selected: Option<&str>,
) -> Result<Option<Value>, String> {
    let Some(admission) = events
        .iter()
        .rev()
        .find(|event| {
            matches!(
                event["action"].as_str(),
                Some(ADMITTED | "check_observation")
            ) && selected.map_or(true, |id| event["eventSha256"] == id)
        })
        .filter(|event| event["action"] == ADMITTED)
    else {
        return Ok(None);
    };
    let (request, request_text) = admission_request(admission)?;
    let mut view = json!({
        "work":work,"observationEventSha256":admission["eventSha256"],
        "state":"admitted_result_unknown","readOnly":true,
        "origin":"delegated","site":request.observer.site,"timeoutMs":request.timeout_ms
    });
    if let Some(event) = result(events, admission) {
        let proof = retained_proof(event).ok_or("Delegated receipt proof is missing")?;
        let receipt = parse_payload::<Receipt>(&string(proof, "payload")?)?;
        view["verdict"] =
            serde_json::to_value(&receipt.verdict).map_err(|error| error.to_string())?;
        view["checkEventSha256"] = event["eventSha256"].clone();
        let verified = verify_proof(&request, request_text, &receipt, proof).is_ok()
            && (event["action"] != "check"
                || run::event_evidence::inspect(loaded, event)
                    .ok()
                    .is_some_and(|items| {
                        items.as_array().is_some_and(|items| {
                            items.len() == 2
                                && items.iter().all(|item| item["status"] == "verified")
                        })
                    }));
        let snapshot = run::RunSnapshot::from_events(loaded, events, source)?;
        let path = ledger::ledger_path(&loaded.state_root, ledger_name, false)?;
        let inputs_current = match snapshot.inputs() {
            run::InputContext::Current(fingerprint) => fingerprint == &request.inputs,
            run::InputContext::Historical => run::inputs::fingerprint(loaded)
                .is_ok_and(|fingerprint| fingerprint == request.inputs),
            _ => false,
        };
        let current = !ledger::claim_path(&path).exists()
            && inputs_current
            && (event["action"] != "check"
                || crate::run_exit::assess(snapshot.state())?
                    .targets
                    .iter()
                    .any(|target| {
                        target.check_event_sha256.as_deref() == event["eventSha256"].as_str()
                    }));
        view["state"] = json!(if !verified {
            "missing_proof"
        } else if !current {
            "stale"
        } else if event["action"] == "check" {
            "completed"
        } else {
            "failed"
        });
        if verified && current {
            view["receipt"] = json!({"verified":true,"requestSha256":receipt.request_sha256,
                "hostSha256":receipt.host_sha256,"producer":receipt.producer,
                "eventSha256":event["eventSha256"]});
        }
    }
    Ok(Some(view))
}

pub(crate) fn verify_inspection(event: &Value) -> Result<Option<Value>, String> {
    let Some(proof) = retained_proof(event) else {
        return Ok(None);
    };
    let request_text = string(proof, "request")?;
    let request = parse_payload::<Request>(&request_text)?;
    let receipt = parse_payload::<Receipt>(&string(proof, "payload")?)?;
    verify_proof(&request, &request_text, &receipt, proof)?;
    Ok(Some(json!({"kind":"remote_receipt", "status":"verified",
        "site":request.observer.site,"hostSha256":receipt.host_sha256,
        "producer":receipt.producer,"requestSha256":receipt.request_sha256,
        "receiptSha256":hash::value(proof)})))
}

pub(crate) fn validate_event(event: &Value) -> Result<(), String> {
    if event["version"] != 8 {
        return Err("Unsupported delegated check event version".into());
    }
    if event["action"] == ADMITTED {
        let (request, _) = admission_request(event)?;
        if event["observation"]
            .as_object()
            .map_or(true, |value| value.len() != 1)
            || !request.validate()
            || event["runId"] != request.run_id
            || event["previousEventSha256"] != request.head
        {
            return Err("Malformed delegated check admission".into());
        }
    } else {
        let proof = retained_proof(event).ok_or("Delegated failure has no retained receipt")?;
        let receipt = parse_payload::<Receipt>(&string(proof, "payload")?)?;
        if event["observation"]
            .as_object()
            .map_or(true, |value| value.len() != 2)
            || !event["observation"]["admissionEventSha256"]
                .as_str()
                .is_some_and(digest)
            || matches!(receipt.verdict, Verdict::Completed { .. })
        {
            return Err("Malformed delegated check failure".into());
        }
    }
    Ok(())
}

pub(crate) fn apply(state: &mut Value, event: &Value) -> Result<(), String> {
    if event["action"] == ADMITTED {
        let (request, _) = admission_request(event)?;
        if state["status"] != "running"
            || state["checkObservation"].is_object()
            || state["delegatedCheck"].is_object()
            || !binding_matches(state, &request)
        {
            return Err("Delegated admission is outside the current full checker slot".into());
        }
        crate::run_value::validate_check_target(state, &request.target)?;
        state["delegatedCheck"] = event.clone();
        state["checkObservation"] = json!({
            "state":"running","origin":"delegated","eventSha256":event["eventSha256"],
            "timeoutMs":request.timeout_ms,"resumeStage":state["currentStage"],
            "binding":{"requirementId":null,"targetEventSha256":request.target}
        });
    } else {
        let proof = retained_proof(event).ok_or("Delegated failure has no receipt proof")?;
        let receipt = matching_receipt(state, event, proof)?;
        let termination_known = match receipt.verdict {
            Verdict::Timeout { termination_known }
            | Verdict::ObservationFailed {
                termination_known, ..
            } => termination_known,
            _ => return Err("Delegated failure has a completed-process receipt".into()),
        };
        state["checkObservation"]["state"] = json!("failed");
        state["checkObservation"]["facts"] = json!({
            "termination":if termination_known {"ended"} else {"unknown"},
            "remoteVerdict":receipt.verdict
        });
        state["currentStage"] = json!(state::lead_stage(state)?);
        state["pendingDisposition"] = json!({"owner":"lead","triggerEventSha256":event["eventSha256"],
            "basisSha256":state["basis"]["sha256"],"kind":"check_observation_failed",
            "findingSha256s":[event["eventSha256"]]});
    }
    Ok(())
}

pub(crate) fn blocks_local(state: &Value, check: &Value) -> Result<bool, String> {
    let (request, _) = admission_request(&state["delegatedCheck"])?;
    Ok(check["targetEventSha256"] == request.target && check["requirementId"].is_null())
}

pub(crate) fn complete(state: &mut Value, event: &Value) -> Result<bool, String> {
    if state["checkObservation"]["origin"] != "delegated" && event.get(FIELD).is_none() {
        if state["delegatedCheck"].is_object() && blocks_local(state, event)? {
            return Err("The original full-check slot belongs to its delegated observation".into());
        }
        return Ok(false);
    }
    let proof = retained_proof(event)
        .ok_or("Only the authenticated receipt can complete the delegated observation")?;
    let receipt = matching_receipt(state, event, proof)?;
    match receipt.verdict {
        Verdict::Completed {
            process,
            stdout,
            stderr,
        } if serde_json::to_value(&process).ok().as_ref() == event.get("result")
            && stream_ref(event, "stdout", &stdout)
            && stream_ref(event, "stderr", &stderr)
            && receipt.duration_ms == event["durationMs"].as_u64().unwrap_or(u64::MAX) => {}
        _ => return Err("Delegated check does not match its verified terminal evidence".into()),
    }
    state["currentStage"] = state["checkObservation"]["resumeStage"].clone();
    state["checkObservation"] = Value::Null;
    Ok(true)
}

fn matching_receipt(state: &Value, event: &Value, proof: &Value) -> Result<Receipt, String> {
    let admission = &state["delegatedCheck"];
    let (request, payload) = admission_request(admission)?;
    let reference = if event["action"] == "check" {
        &event["observationEventSha256"]
    } else {
        &event["observation"]["admissionEventSha256"]
    };
    let receipt = parse_payload::<Receipt>(&string(proof, "payload")?)?;
    if state["checkObservation"]["origin"] != "delegated"
        || state["checkObservation"]["state"] != "running"
        || *reference != admission["eventSha256"]
        || proof["request"] != payload
        || event["previousEventSha256"] != admission["eventSha256"]
        || !binding_matches(state, &request)
        || !receipt.validate(&request, payload)
        || (event["action"] == "check"
            && (event["acquisition"] != "observed"
                || !event["requirementId"].is_null()
                || event["targetEventSha256"] != request.target
                || event["configSha256"] != request.origin.config_sha256
                || event["inputsSha256"] != request.inputs
                || event["subjectSha256"] != request.subject
                || event["checkCommandSha256"] != request.command_sha256))
    {
        return Err(
            "Delegated receipt does not match the admitted Work, attempt and inputs".into(),
        );
    }
    Ok(receipt)
}

fn retained_proof(event: &Value) -> Option<&Value> {
    if event["action"] == FAILED {
        event["observation"].get(FIELD)
    } else {
        event.get(FIELD)
    }
}

fn verify_proof(
    request: &Request,
    request_text: &str,
    receipt: &Receipt,
    proof: &Value,
) -> Result<(), String> {
    let payload = string(proof, "payload")?;
    if !request.validate()
        || !receipt.validate(request, request_text)
        || proof["request"] != request_text
    {
        return Err("Authenticated receipt does not match its admitted execution".into());
    }
    ssh::verify(
        &request.observer.public_key,
        ssh::RECEIPT,
        &payload,
        &string(proof, "signature")?,
    )
}

fn admission_request(event: &Value) -> Result<(Request, &str), String> {
    let payload = event["observation"]["payload"]
        .as_str()
        .ok_or("Delegated admission payload is missing")?;
    Ok((parse_payload(payload)?, payload))
}

fn result<'a>(events: &'a [Value], admission: &Value) -> Option<&'a Value> {
    events.iter().find(|event| {
        (event["action"] == "check" && event["observationEventSha256"] == admission["eventSha256"])
            || (event["action"] == FAILED
                && event["observation"]["admissionEventSha256"] == admission["eventSha256"])
    })
}

fn current(loaded: &Loaded, state: &Value, events: &[Value]) -> Result<(), String> {
    if state["version"] != 8
        || state["status"] != "running"
        || state["checkObservationProtocol"] != run::check_observation::PROTOCOL
        || !state["projectContinuation"].is_null()
        || !state["verificationPreparationProtocol"].is_null()
        || state["quarantineVerification"].is_object()
    {
        return Err("This Work configuration is incompatible with delegated full checks".into());
    }
    let observed = hash::text(&loaded.source);
    if state["configSha256"] != observed {
        return Err(crate::drift::refusal(
            crate::drift::Class::CheckObservationConfiguration,
            state["configSha256"].as_str().unwrap_or_default(),
            Some(&observed),
            None,
            crate::drift::Route::ProjectContext {
                config: &loaded.path,
            },
        ));
    }
    ledger::predecessor(loaded, events.first().ok_or("Work start is unavailable")?)?;
    run::check_observation::assert_current(loaded, state)?;
    run::assert_no_drift(loaded, state)?;
    run::artifact::assert_current(loaded, state)?;
    crate::memory::contextual::assert_plan(loaded, state)
}

fn binding_matches(state: &Value, request: &Request) -> bool {
    state["runId"] == request.run_id
        && state["attempt"] == request.attempt
        && state["subject"]["sha256"] == request.subject
        && state["inputsSha256"] == request.inputs
        && state["configSha256"] == request.origin.config_sha256
        && hash::value(&state["checkPolicy"]) == request.policy_sha256
}

fn append(
    path: &ledger::LedgerPath,
    events: &[Value],
    source: &str,
    event: &Value,
) -> Result<(), String> {
    let mut proof = events.to_vec();
    proof.push(event.clone());
    state::reduce(&proof)?;
    ledger::append(path, event, false, source)
}

fn fence_path(loaded: &Loaded, path: &ledger::LedgerPath) -> Result<(), String> {
    if ledger::claim_path(path).exists() {
        return Err("The original Work was superseded".into());
    }
    crate::project::git_preflight::refuse_tracked_targets(
        &loaded.state_root,
        &[&path.path, &path.lock],
    )
}

fn string(value: &Value, field: &str) -> Result<String, String> {
    value[field]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("Delegation field {field} is unavailable"))
}

fn stream_ref(event: &Value, name: &str, stream: &Stream) -> bool {
    event[name]["bytes"] == stream.bytes && event[name]["sha256"] == stream.sha256
}

#[cfg(target_os = "linux")]
fn verify_streams(receipt: &Receipt, stdout: &[u8], stderr: &[u8]) -> Result<(), String> {
    let valid = match &receipt.verdict {
        Verdict::Completed {
            stdout: out,
            stderr: err,
            ..
        } => out.matches(stdout) && err.matches(stderr),
        _ => stdout.is_empty() && stderr.is_empty(),
    };
    if !valid {
        return Err("Transferred captures differ from the delegated outcome".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn retained_stream(
    loaded: &Loaded,
    directory: &str,
    id: &str,
    stream: &str,
    bytes: &[u8],
) -> Result<Value, String> {
    let path = format!("{directory}/verify-{id}-{stream}.raw");
    if let Some(retained) = read(loaded, &path, CAPTURE_BYTES)? {
        if retained != bytes {
            return Err("Delegated capture conflicts with already retained bytes".into());
        }
    } else {
        keep(loaded, &path, bytes)?;
    }
    Ok(json!({"root":"state","path":path,"bytes":bytes.len(),"sha256":hash::bytes(bytes)}))
}
