// Records durable check admission and failure facts in the ledger.
// Refuses unknown-origin recovery for ineligible observations; see `src/run/mod.rs`.
//! Durable admission and failure facts inside the canonical run ledger.
//! Admission prevents concurrent execution; an unresolved effect never grants
//! another execution. Only an observed check supplies check evidence.
use super::*;

pub(crate) const PROTOCOL: u64 = 1;
pub(crate) const MAX_TIMEOUT_MS: u64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnknownOriginKind {
    NativeFailure,
    ConfiguredLeadReport,
}

pub(crate) struct UnknownOrigin<'a> {
    pub(crate) kind: UnknownOriginKind,
    pub(crate) admission: &'a Value,
    pub(crate) event: &'a Value,
}

impl UnknownOriginKind {
    pub(crate) fn marker_value(self) -> Option<&'static str> {
        match self {
            Self::NativeFailure => None,
            Self::ConfiguredLeadReport => Some("configured_lead_reported"),
        }
    }
}

/// The single source for quarantine eligibility and provenance. A report is
/// distinct from a native failure and never fills unobserved failure facts.
pub(crate) fn unknown_origin<'a>(
    state: &Value,
    events: &'a [Value],
) -> Result<UnknownOrigin<'a>, String> {
    let observation = &state["checkObservation"];
    let kind = match observation["state"].as_str() {
        Some("failed") if observation["facts"]["termination"] == "unknown" => {
            UnknownOriginKind::NativeFailure
        }
        Some("reported_lost") if observation["provenance"] == "configured_lead_reported" => {
            UnknownOriginKind::ConfiguredLeadReport
        }
        _ => return Err("observation is not a durable unresolved unknown origin".into()),
    };
    let admission = events
        .iter()
        .find(|event| {
            event["action"] == "check_observation"
                && event["eventSha256"] == observation["eventSha256"]
        })
        .ok_or("unknown observation admission is missing")?;
    let event = events
        .iter()
        .rev()
        .find(|event| {
            event["observation"]["admissionEventSha256"] == admission["eventSha256"]
                && match kind {
                    UnknownOriginKind::NativeFailure => {
                        event["action"] == "check_observation_failed"
                            && event["observation"]["facts"] == observation["facts"]
                    }
                    UnknownOriginKind::ConfiguredLeadReport => {
                        event["action"] == crate::run::lost_observation::ACTION
                            && event["eventSha256"] == observation["reportEventSha256"]
                    }
                }
        })
        .ok_or("unknown observation origin event is missing")?;
    if events.iter().any(|event| {
        (event["action"] == "check" && event["observationEventSha256"] == admission["eventSha256"])
            || (event["action"] == "check_observation_recovered"
                && event["observation"]["admissionEventSha256"] == admission["eventSha256"])
    }) {
        return Err("unknown observation admission has a committed check or recovery".into());
    }
    Ok(UnknownOrigin {
        kind,
        admission,
        event,
    })
}

/// New marked observations execute only the run's frozen configuration and
/// its still-current selected contract. Historical runs retain drift warnings.
fn frozen_config_required(loaded: &Loaded, state: &Value) -> String {
    let current = std::fs::read_to_string(&loaded.path)
        .map(|source| crate::evidence::hash::text(&source))
        .ok();
    crate::drift::refusal(
        crate::drift::Class::CheckObservationConfiguration,
        state["configSha256"].as_str().unwrap_or_default(),
        current.as_deref(),
        None,
        crate::drift::Route::Supersede {
            ledger: None,
            config: Some(&loaded.path),
        },
    )
}

pub(crate) fn assert_current(loaded: &Loaded, state: &Value) -> Result<(), String> {
    if state["checkObservationProtocol"] != PROTOCOL {
        return Ok(());
    }
    let path = loaded
        .path
        .to_str()
        .ok_or("configuration path is not UTF-8")?;
    let current = crate::config::load(Some(path))?;
    if current.path != loaded.path
        || current.control_root != loaded.control_root
        || current.product_root != loaded.product_root
        || current.state_root != loaded.state_root
        || current.mode != loaded.mode
        || current.project_id != loaded.project_id
    {
        return Err(frozen_config_required(loaded, state));
    }
    crate::run::guidance_continuity::assert_config_current(&current, state)
        .map_err(|_| frozen_config_required(loaded, state))?;
    crate::project::architecture::assert_current(&current)?;
    crate::run::verification_preparation::assert_checker_sources_current(state)
}

pub(crate) fn timeout(value: Option<&str>) -> Result<u64, String> {
    let value = value
        .map(|v| parse_positive("--timeout-ms", v))
        .transpose()?
        .unwrap_or(DEFAULT_OBSERVE_TIMEOUT_MS);
    if value > MAX_TIMEOUT_MS {
        return Err(format!("--timeout-ms must be at most {MAX_TIMEOUT_MS}"));
    }
    Ok(value)
}

pub(crate) fn event(
    state: &Value,
    last: &Value,
    action: &str,
    details: Value,
) -> Result<Value, String> {
    Ok(run_state::make_event(json!({
        "version": 8, "kind": "run", "producer": crate::producer::evidence_for_version(8),
        "action": action, "runId": state["runId"], "observation": details,
        "previousEventSha256": last["eventSha256"], "timestamp": nondecreasing(&last["timestamp"])?
    })))
}

/// The refusal of a second check while one observation is admitted: the
/// observation, whether it is still running or failed, and the route that
/// reads it. `work` is the Work the refused command named, when known.
pub(crate) fn admitted_refusal(
    observation: &Value,
    work: Option<&str>,
    config: &std::path::Path,
) -> String {
    let slot = crate::emitted::slot("WORK");
    let detail = crate::emitted::command_line(
        &["work", "detail", work.unwrap_or(&slot), "--view", "action"],
        Some(config),
    );
    let event = observation["eventSha256"].as_str().unwrap_or("unknown");
    let on = work.map_or_else(|| "this Work".to_owned(), |work| format!("Work {work}"));
    if observation["state"] == "reported_lost" {
        format!("check observation {event} on {on} has a configured-Lead lost-caller report; execution remains unknown and no check was launched. Read it with {detail}")
    } else if observation["state"] == "running" {
        format!("check observation {event} is running on {on}: admitted, no end recorded yet; no check was launched. Read it with {detail}")
    } else {
        format!("check observation {event} on {on} failed without a check result; no check was launched. Read it and follow the Lead decision with {detail}")
    }
}

pub(super) fn admit(
    loaded: &Loaded,
    path: &run_ledger::LedgerPath,
    source: &mut String,
    state: &Value,
    events: &[Value],
    identity: Value,
    timeout_ms: u64,
) -> Result<Option<Value>, String> {
    if state["checkObservationProtocol"] != PROTOCOL {
        return Ok(None);
    }
    assert_current(loaded, state)?;
    // The recorder's identity is durably part of the admission: if this
    // process ends before recording the outcome, the next check can tell the
    // observer ended instead of refusing forever.
    if state["delegatedCheck"]["observation"]["payload"].is_string()
        && crate::run::remote_check::blocks_local(state, &identity)?
    {
        return Err("The current full-check slot is owned by its delegated observation".into());
    }
    let observer = crate::host::codex_exec::observer_identity();
    let details = json!({"binding": identity, "timeoutMs": timeout_ms,
        "perStreamBytes": crate::run_value::MAX_CAPTURE_BYTES, "combinedBytes": 16 * 1_048_576,
        "state": "running",
        "observer": {"pid": observer.pid, "startTimeTicks": observer.start_time_ticks,
            "context": crate::run::observer_context::current()}});
    if let Some(current) = state.get("checkObservation").filter(|v| v.is_object()) {
        if current["binding"] != details["binding"] || current["timeoutMs"] != timeout_ms {
            return Err("check observation binding or execution limit changed; inspect the current Work decision".into());
        }
        return Err(admitted_refusal(current, None, &loaded.path));
    }
    // Re-read and revalidate under the ledger lock immediately before the
    // durable admission. Marked advisory-only config edits are allowed; the
    // frozen influence projection and strict source checks still apply.
    assert_current(loaded, state)?;
    let admission = event(
        state,
        events.last().ok_or("run ledger has no head")?,
        "check_observation",
        details,
    )?;
    let mut all = events.to_vec();
    all.push(admission.clone());
    run_state::reduce(&all)?;
    append(path, &admission, false, source)?;
    *source = load_at(loaded, path)?.2;
    Ok(Some(admission))
}

pub(super) fn fail(
    loaded: &Loaded,
    path: &run_ledger::LedgerPath,
    admission: Option<&Value>,
    facts: Value,
) -> Result<Value, String> {
    let Some(admission) = admission else {
        return Err("observation failed without recovery protocol".into());
    };
    with_lock(path, || {
        let (_, events, source) = load_at(loaded, path)?;
        // An acknowledged check always wins over a later storage/response error.
        if let Some(check) = events.iter().find(|e| {
            e["action"] == "check" && e["observationEventSha256"] == admission["eventSha256"]
        }) {
            return Ok(json!({"valid": true, "event": check, "recovered": true}));
        }
        let state = run_state::reduce(&events)?;
        let details = json!({"admissionEventSha256": admission["eventSha256"], "facts": facts});
        let failure = event(
            &state,
            events.last().ok_or("run ledger has no head")?,
            "check_observation_failed",
            details,
        )?;
        let mut all = events;
        all.push(failure.clone());
        run_state::reduce(&all)?;
        append(path, &failure, false, &source)?;
        Ok(json!({"valid": true, "observationFailure": failure, "checkRecorded": false}))
    })
}

/// Whether a running admission's recorder is known to have ended. A live or
/// unverifiable recorder is never closed, and an admission recorded by a
/// version that stored no observer stays open as it was.
pub(crate) fn observer_ended(observation: &Value) -> bool {
    if let Some(context) = observation["observer"].get("context") {
        if !observation["observer"]["startTimeTicks"]
            .as_u64()
            .is_some_and(|ticks| ticks > 0)
            || !crate::run::observer_context::matching(
                context,
                &crate::run::observer_context::current(),
            )
        {
            return false;
        }
    }
    let Some(pid) = observation["observer"]["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return false;
    };
    let identity = crate::host::codex_exec::ProcessIdentity {
        pid,
        process_group: None,
        start_time_ticks: observation["observer"]["startTimeTicks"].as_u64(),
    };
    crate::host::codex_exec::observer_liveness(&identity)
        == crate::host::codex_exec::ProcessLiveness::Ended
}

/// Close an admission whose recorder ended before recording the outcome. The
/// execution's end is unknown, so the failure facts are the conservative
/// unknown termination the existing quarantine decision already owns; the
/// normal failure path records it and raises the Lead's observation decision.
pub(crate) fn close_dead_admission(
    loaded: &Loaded,
    ledger: &str,
    admission: &Value,
) -> Result<Value, String> {
    let (path, _, _) = load(loaded, ledger)?;
    let facts = json!({
        "process": Value::Null,
        "processStarted": true,
        "groupEnded": false,
        "captureReadersEnded": false,
        "captureAvailability": "unavailable",
        "durationMs": 0,
        "capture": "disabled",
        "deadlineExceeded": false,
        "partialCaptures": [],
        "storageStage": "capture",
        "storage": "not_committed",
        "termination": "unknown",
        "diagnostic": "the process observing this check ended before recording its result; the execution's end is unknown",
        "cleanupErrorCount": 0,
        "remainingOwnedPathCount": 0
    });
    fail(loaded, &path, Some(admission), facts)
}

/// The operation identity of an admitted observation. A selected verification
/// preparation records it; an unselected one derives it exactly as the
/// observation did, from its binding and the ledger source through admission.
fn operation_id(observation: &Value, events: &[Value], source: &str) -> Result<String, String> {
    let binding = &observation["binding"];
    if let Some(operation) = binding.get("verificationOperationId") {
        return operation
            .as_str()
            .filter(|operation| {
                operation.len() == 64
                    && operation
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .map(str::to_owned)
            .ok_or("selected verification operation identity is invalid".into());
    }
    if binding.get("verificationPreparationSha256").is_some() {
        return Err("incomplete selected verification operation identity".into());
    }
    let index = events
        .iter()
        .position(|event| event["eventSha256"] == observation["eventSha256"])
        .ok_or("check admission is missing from its ledger")?;
    let prefix = source
        .split('\n')
        .take(index + 1)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(hash::value(&json!({
        "identity": binding,
        "ledgerSourceSha256": hash::text(&format!("{prefix}\n")),
    })))
}

/// Whether the admitted observation may have left an owned effect its
/// storage-unknown outcome keeps unresolved: a retained partial capture, or a
/// selected verification operation's owned scratch. A retry neither closes
/// nor appends over such an effect; only explicit recovery does.
pub(crate) fn retained_effect(
    loaded: &Loaded,
    ledger: &str,
    observation: &Value,
) -> Result<bool, String> {
    let (_, events, source) = load(loaded, ledger)?;
    let operation = operation_id(observation, &events, &source)?;
    let state_dir = loaded
        .state_root
        .join(crate::project::layout_types::state_namespace());
    let marker = format!("check-partial-{operation}-");
    let retained = std::fs::read_dir(state_dir.join("artifacts"))
        .ok()
        .is_some_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&marker))
            })
        });
    if retained {
        return Ok(true);
    }
    if observation["binding"]
        .get("verificationOperationId")
        .is_none()
    {
        return Ok(false);
    }
    let run = observation["binding"]["runId"]
        .as_str()
        .ok_or("run identity is missing")?;
    Ok(state_dir
        .join("verification")
        .join(run)
        .join(&operation)
        .is_dir())
}

/// The refusal of a retry that would close or append over a retained effect.
pub(crate) fn retained_refusal(
    observation: &Value,
    work: Option<&str>,
    config: &std::path::Path,
) -> String {
    let slot = crate::emitted::slot("WORK");
    let detail = crate::emitted::command_line(
        &["work", "recover-check", work.unwrap_or(&slot), "--json"],
        Some(config),
    );
    let event = observation["eventSha256"].as_str().unwrap_or("unknown");
    let on = work.map_or_else(|| "this Work".to_owned(), |work| format!("Work {work}"));
    format!("check observation {event} on {on} ended without recording its result and retains a partial capture or an owned verification effect; a retry neither closes nor appends over it. Recover a known-ended storage failure with {detail}, or block this Work")
}

/// Where an unrecorded observation failure is read: the Work, or the run.
fn failure_read(work: Option<&str>, ledger: &str) -> crate::emitted::Route {
    match work {
        Some(work) => crate::emitted::Route::new(["work", "detail", work, "--json"]),
        None => crate::emitted::Route::new(["run", "status", ledger, "--json"]),
    }
}

pub(super) fn record_failure(
    loaded: &Loaded,
    ledger: &str,
    path: &run_ledger::LedgerPath,
    admission: Option<&Value>,
    facts: Value,
) -> Result<Value, String> {
    fail(loaded, path, admission, facts.clone()).map_err(|error| {
        let work = canonical_work_for_ledger(path).ok();
        let route = failure_read(work.as_deref(), ledger).config(&loaded.path).within(2048);
        format!("EXITBIND_JSON:{}", json!({
            "effect": "unknown", "checkRecorded": false, "durableFailureRecorded": false,
            "work": work, "reason": {"code": "observation_failure_storage_unavailable"},
            "observation": facts, "diagnostic": crate::drift::plain(&error).chars().filter(|c| !c.is_control()).take(512).collect::<String>(),
            "nextAction": {"type": "inspect", "safe": true, "command": route.argv_value(),
                "sameConfigRequired": route.needs_config(), "sameExecutableRequired": route.needs_executable()},
            "recovery": "the admitted execution remains unresolved; inspect or stop, never retry"
        }))
    })
}

pub(crate) fn committed_replay(
    loaded: &Loaded,
    ledger: &str,
    timeout_ms: Option<&str>,
) -> Result<Option<Value>, String> {
    replay_for_operation(loaded, ledger, timeout_ms, None)
}

pub(crate) fn replay_for_operation(
    loaded: &Loaded,
    ledger: &str,
    timeout_ms: Option<&str>,
    operation: Option<(&str, Option<&str>)>,
) -> Result<Option<Value>, String> {
    let timeout_ms = timeout(timeout_ms)?;
    let (path, events, _) = load(loaded, ledger)?;
    if events
        .first()
        .map_or(true, |start| start["checkObservationProtocol"] != PROTOCOL)
    {
        return Ok(None);
    }
    let state = reduce_live(loaded, &events)?;
    let Some(check) = replay_candidate(loaded, &path, &state, &events, timeout_ms, operation)?
    else {
        return Ok(None);
    };
    super::continuation_effect::recover_observed_check(loaded, ledger, &check)?;
    Ok(Some(
        json!({"valid": true, "event": check, "recovered": true}),
    ))
}

/// Assess the same replay admission against the already captured Work
/// snapshot without recovering an operation or executing a check.
pub(crate) fn replay_refusal_for_pending(
    loaded: &Loaded,
    ledger: &str,
    snapshot: &RunSnapshot,
    target: &str,
    requirement_id: Option<&str>,
) -> Result<(), String> {
    let path = ledger_path(&loaded.state_root, ledger, false)?;
    replay_candidate(
        loaded,
        &path,
        snapshot.state(),
        snapshot.events(),
        timeout(None)?,
        Some((target, requirement_id)),
    )?;
    Ok(())
}

fn replay_candidate(
    loaded: &Loaded,
    path: &super::ledger::LedgerPath,
    state: &Value,
    events: &[Value],
    timeout_ms: u64,
    operation: Option<(&str, Option<&str>)>,
) -> Result<Option<Value>, String> {
    if events
        .first()
        .map_or(true, |start| start["checkObservationProtocol"] != PROTOCOL)
    {
        return Ok(None);
    }
    if claim_path(path).exists() {
        return Err(
            "run has been superseded; committed replay cannot provide current authority".into(),
        );
    }
    if state["checkObservationProtocol"] != PROTOCOL || state["status"] != "running" {
        return Ok(None);
    }
    let attested = super::environmental_check::attested(state);
    let Some(check) = events.iter().rev().find(|e| {
        e["action"] == "check"
            && e.get("observationEventSha256").is_some()
            && e["eventSha256"]
                .as_str()
                .map_or(true, |sha| !attested.contains(sha))
            && operation.map_or(true, |(target, requirement)| {
                e["targetEventSha256"] == target && e["requirementId"].as_str() == requirement
            })
    }) else {
        return Ok(None);
    };
    let Some(admission) = events
        .iter()
        .find(|e| e["eventSha256"] == check["observationEventSha256"])
    else {
        return Err("check admission is missing".into());
    };
    if original_binding_current(loaded, state, admission, timeout_ms)? {
        crate::run::artifact::assert_current(loaded, state)?;
        Ok(Some(check.clone()))
    } else {
        Ok(None)
    }
}

/// Check the original admission against current inputs without altering its
/// ledger, restoring continuation state, or selecting another operation.
fn original_binding_current(
    loaded: &Loaded,
    state: &Value,
    admission: &Value,
    timeout_ms: u64,
) -> Result<bool, String> {
    let binding = &admission["observation"]["binding"];
    if crate::run_value::validate_check_target(
        state,
        binding["targetEventSha256"].as_str().unwrap_or(""),
    )
    .is_err()
    {
        return Ok(false);
    }
    assert_current(loaded, state)?;
    let policy = active_check_policy(state, binding["requirementId"].as_str())?;
    if state.get("verificationPreparationProtocol").is_some() {
        let sources = crate::run::verification_preparation::current_checker_sources(
            loaded,
            state,
            &policy.command,
        )?;
        let operation_id = binding["verificationOperationId"]
            .as_str()
            .ok_or("committed preparation replay has no operation identity")?;
        let preparation =
            crate::run::verification_preparation::planned(loaded, state, operation_id, &sources)?
                .ok_or("committed preparation replay lost its selected recipe")?;
        if binding["verificationPreparationSha256"] != preparation.sha256()? {
            return Err(
                "committed check replay refused changed preparation recipe or checker sources"
                    .into(),
            );
        }
    } else if binding.get("verificationPreparationSha256").is_some()
        || binding.get("verificationOperationId").is_some()
    {
        return Err("committed check replay has preparation fields for an unselected run".into());
    }
    // The result may be returned only while the exact frozen influence remains
    // current, even if an advisory-only field changed after the first check.
    assert_current(loaded, state)?;
    if binding["observerExecutableSha256"] != crate::producer::build_identity()["executableSha256"]
        || admission["producer"] != crate::producer::evidence_for_version(8)
        || binding["inputsSha256"] != live_inputs(state)?
        || binding["configSha256"] != state["configSha256"]
        || binding["subjectSha256"] != state["subject"]["sha256"]
        || binding["checkCommandSha256"] != policy.command_sha256
        || admission["observation"]["timeoutMs"] != timeout_ms
    {
        return Err("committed check replay refused changed binding, policy, configuration or execution limit".into());
    }
    Ok(true)
}

/// Verify the evidence of this exact admission. The caller owns the
/// historical verdict view, including cases that cannot have a receipt.
pub(crate) fn verify_lookup(
    loaded: &Loaded,
    ledger: &str,
    snapshot: &RunSnapshot,
    admission: &Value,
    check: &Value,
) -> Result<&'static str, String> {
    let path = ledger_path(&loaded.state_root, ledger, false)?;
    let state = snapshot.state();
    if claim_path(&path).exists()
        || super::environmental_check::attested(state)
            .contains(check["eventSha256"].as_str().unwrap_or_default())
        || !super::observer_context::matching(
            &admission["observation"]["observer"]["context"],
            &super::observer_context::current(),
        )
        || !original_binding_current(
            loaded,
            state,
            admission,
            admission["observation"]["timeoutMs"]
                .as_u64()
                .ok_or("observation lacks a deadline")?,
        )?
    {
        return Ok("stale");
    }
    // Missing capture is a fact about this original event. Establish it
    // before asking whether the event still occupies its check slot.
    if check["acquisition"] != "observed"
        || ["stdout", "stderr"]
            .iter()
            .any(|stream| check.get(*stream).is_none())
        || !super::event_evidence::inspect(loaded, check)
            .ok()
            .is_some_and(|value| {
                value
                    .as_array()
                    .is_some_and(|items| items.iter().all(|item| item["status"] == "verified"))
            })
    {
        return Ok("missing_proof");
    }
    crate::run::artifact::assert_current(loaded, state)?;
    let current = crate::run_exit::assess(state)?
        .targets
        .iter()
        .any(|target| target.check_event_sha256.as_deref() == check["eventSha256"].as_str());
    Ok(if current { "verified" } else { "stale" })
}
