// Tests Goal journal revision encoding and readback.
// Cases avoid rewriting unchanged source text; see `src/session_goal/journal_form.rs`.
//! FR55-15: a Goal journal grows by what changed, old journals read
//! unchanged, and recovery reads a complete journal past the former 16 MiB
//! bound (R55's was 17,987,800 B in 114 records when recovery refused it).

use super::*;
use crate::session_goal::{read_for_recovery, records_from_raw, sealed};

/// A complete Goal journal written by the release before change records
/// (`goal incorporate`, three `goal require` from one card, `goal cover`).
const COMPLETE_FIXTURE: &str =
    include_str!("../../../tests/fixtures/session-goal-complete-records.jsonl");

fn sha(seed: usize) -> String {
    format!("{seed:064x}")
}

fn work(seed: usize) -> String {
    format!("smw_{}", sha(seed))
}

/// Deterministic card-like text of about `bytes` bytes.
fn card(seed: usize, bytes: usize) -> String {
    let mut text = format!("# Task card {seed}\n\n");
    let mut line = 0;
    while text.len() < bytes {
        line += 1;
        text.push_str(&format!(
            "Step {line} of card {seed}: the requirement holds when its named check passes and the field report counts it.\n"
        ));
    }
    text
}

fn member(seed: usize, observed: &str) -> Value {
    json!({
        "configPath": "/fixture/control/exitbind.json",
        "configSha256": sha(1),
        "host": "claude",
        "localIdentitySha256": sha(2),
        "ownerIdentitySha256": sha(2),
        "ownerProjectId": "fixture_project",
        "parentGoalId": "R55",
        "parentObservedGoalEventSha256": observed,
        "productRoot": "/fixture/product",
        "projectIdentitySha256": sha(3),
        "sessionKey": sha(4),
        "startEventSha256": sha(1000 + seed),
        "stateRoot": "/fixture/state",
        "work": work(seed),
        "workGoalSha256": sha(5),
    })
}

fn admission(seed: usize) -> Value {
    let mut value = member(seed, &sha(6));
    let object = value.as_object_mut().unwrap();
    object.remove("startEventSha256");
    object.insert("startIntentSha256".into(), json!(sha(2000 + seed)));
    value
}

fn requirement(index: usize, text: &str) -> Value {
    json!({
        "history": [],
        "id": format!("S{index}"),
        "revision": 1,
        "source": {
            "coverageConfirmed": false,
            "ref": ".git/task-card.md",
            "sha256": crate::evidence::hash::text(text),
            "text": text,
        },
        "text": format!("Requirement S{index} holds when its check passes."),
    })
}

fn mapping(index: usize) -> Value {
    json!({
        "active": index % 3 != 0,
        "requirement": {
            "id": format!("S{}", index % 29),
            "revision": 1,
            "sourceSha256": sha(7),
            "text": format!("Mapping {index}: the Work proves its requirement with a named test and a counted field-report line."),
        },
        "startEventSha256": sha(3000 + index),
        "work": work(index % 22),
    })
}

/// The first record of an R55-shaped Goal: 29 requirements whose sources
/// are 11 distinct cards of 4-11 KB, 93 mappings, 22 journey members.
fn r55_shaped() -> Value {
    let cards = (0..11)
        .map(|seed| card(seed, 4_000 + seed * 650))
        .collect::<Vec<_>>();
    let goal = json!({
        "kind": "lead_session_goal",
        "version": 4,
        "goalId": "R55",
        "revision": 1,
        "goal": "R55-shaped fixture Goal",
        "source": {"owner": "lead", "kind": "explicit_incorporation"},
        "predecessor": null,
        "successorOf": null,
        "obligations": [],
        "findings": [],
        "blockers": [],
        "decisions": [],
        "externalActions": [],
        "categories": {"obligations": "considered"},
        "closure": {"closed": false, "revision": null, "resultRefs": []},
        "continuation": {
            "kind": "goal_requirements",
            "version": 2,
            "projectIdentity": sha(3),
            "source": {"coverageConfirmed": true, "ref": ".git/task-card.md", "sha256": sha(8), "text": cards[0]},
            "requirements": (0..29).map(|index| requirement(index, &cards[index % 11])).collect::<Vec<_>>(),
            "mappings": (0..93).map(mapping).collect::<Vec<_>>(),
        },
        "journeyMembershipProtocol": 2,
        "journeyMembers": (0..22).map(|seed| member(seed, &sha(9))).collect::<Vec<_>>(),
        "journeyIntegrations": [],
        "journeyAdmissions": [],
    });
    sealed(goal, None)
}

/// The next revision of `previous`, changed the way R55 revisions change
/// (mapping, member, admission, coverage, requirement history, finding).
fn revise(previous: &Value, step: usize) -> Value {
    let mut next = previous.clone();
    let revision = previous["revision"].as_u64().unwrap();
    next["revision"] = json!(revision + 1);
    next["predecessor"] = json!({"goalId": previous["goalId"], "revision": revision});
    let observed = previous["eventSha256"].clone();
    match step % 7 {
        0 => next["continuation"]["mappings"]
            .as_array_mut()
            .unwrap()
            .push(mapping(100 + step)),
        1 => next["continuation"]["mappings"][step % 93]["active"] = json!(step % 2 == 0),
        2 => next["journeyMembers"][step % 22]["parentObservedGoalEventSha256"] = observed,
        3 => next["journeyAdmissions"] = json!([admission(500 + step)]),
        4 => next["journeyAdmissions"] = json!([]),
        5 => {
            let confirmed = previous["continuation"]["source"]["coverageConfirmed"] != true;
            next["continuation"]["source"]["coverageConfirmed"] = json!(confirmed);
        }
        _ => {
            next["continuation"]["requirements"][step % 29]["history"]
                .as_array_mut()
                .unwrap()
                .push(json!({"revision": step, "text": format!("Earlier wording {step}.")}));
            next["findings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id": format!("F{step}"), "text": format!("Finding {step}."), "disposition": "open", "resultRefs": []}));
        }
    }
    let object = next.as_object_mut().unwrap();
    object.remove("eventSha256");
    object.remove("previousEventSha256");
    sealed(next, Some(previous))
}

/// The stored journal of logical `records`, written through `stored`.
fn journal(records: &[Value]) -> (String, Vec<usize>) {
    let mut raw = String::new();
    let mut sizes = Vec::new();
    for (index, record) in records.iter().enumerate() {
        let line =
            serde_json::to_string(&stored(record, index.checked_sub(1).map(|i| &records[i])))
                .unwrap();
        sizes.push(line.len() + 1);
        raw.push_str(&line);
        raw.push('\n');
    }
    (raw, sizes)
}

fn observation_loaded(root: &std::path::Path, state: &std::path::Path) -> crate::config::Loaded {
    crate::config::Loaded {
        config: json!({}),
        agents: std::collections::BTreeMap::new(),
        lead: None,
        architecture_contract: None,
        capabilities: Vec::new(),
        workflows: std::collections::BTreeMap::new(),
        verification_preparation: None,
        path: root.join("exitbind.json"),
        control_root: root.to_owned(),
        product_root: root.to_owned(),
        state_root: state.to_owned(),
        mode: crate::project::layout_types::Mode::Portable,
        project_id: None,
        source: "{}".into(),
    }
}

#[test]
fn r55_shaped_revisions_store_only_what_changed() {
    let mut records = vec![r55_shaped()];
    for step in 0..100 {
        let next = revise(records.last().unwrap(), step);
        records.push(next);
    }
    let (raw, sizes) = journal(&records);
    let complete = serde_json::to_string(&records[100]).unwrap().len();
    let largest = sizes[1..].iter().copied().max().unwrap();
    eprintln!(
        "R55-shaped: first record {} B, latest complete record {complete} B; 100 revisions stored {} B, largest {largest} B, mean {} B",
        sizes[0],
        sizes[1..].iter().sum::<usize>(),
        sizes[1..].iter().sum::<usize>() / 100
    );
    assert!(complete > 250_000, "the fixture is R55-sized");
    assert!(largest < 10 * 1024, "a revision adds less than 10 KB");
    assert_eq!(records_from_raw(Some(&raw)).unwrap(), records);
}

#[test]
fn a_card_sourced_requirement_is_not_written_again() {
    let text = card(42, 9_400);
    let mut base = r55_shaped();
    let object = base.as_object_mut().unwrap();
    object.remove("eventSha256");
    object.remove("previousEventSha256");
    base["continuation"]["source"]["text"] = json!(text);
    base["continuation"]["requirements"] = json!([]);
    let mut records = vec![sealed(base, None)];
    for index in 0..12 {
        let previous = records.last().unwrap();
        let mut next = previous.clone();
        next["revision"] = json!(index + 2);
        next["predecessor"] = json!({"goalId": "R55", "revision": index + 1});
        next["continuation"]["requirements"]
            .as_array_mut()
            .unwrap()
            .push(requirement(index, &text));
        let object = next.as_object_mut().unwrap();
        object.remove("eventSha256");
        object.remove("previousEventSha256");
        let next = sealed(next, Some(previous));
        records.push(next);
    }
    let (raw, sizes) = journal(&records);
    let complete_growth = serde_json::to_string(&records[12]).unwrap().len()
        - serde_json::to_string(&records[11]).unwrap().len();
    eprintln!(
        "R56-shaped registration of a 9.4 KB card: complete record grows {complete_growth} B; stored change {} B",
        sizes[12]
    );
    assert!(complete_growth > 9_400);
    assert!(sizes[1..].iter().all(|size| *size < 1_024));
    assert_eq!(records_from_raw(Some(&raw)).unwrap(), records);
}

#[test]
fn a_journal_of_complete_records_reads_unchanged() {
    let records = records_from_raw(Some(COMPLETE_FIXTURE)).unwrap();
    let lines = COMPLETE_FIXTURE
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 5);
    assert_eq!(records, lines);
    // A new revision on top of it is stored as a change and reads back.
    let previous = records.last().unwrap();
    let mut next = previous.clone();
    let text = previous["continuation"]["requirements"][0]["source"]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    next["revision"] = json!(6);
    next["predecessor"] = json!({"goalId": previous["goalId"], "revision": 5});
    next["continuation"]["requirements"]
        .as_array_mut()
        .unwrap()
        .push(requirement(4, &text));
    let object = next.as_object_mut().unwrap();
    object.remove("eventSha256");
    object.remove("previousEventSha256");
    let next = sealed(next, Some(previous));
    let line = stored(&next, Some(previous));
    assert_eq!(line["kind"], CHANGE_KIND);
    let raw = format!("{COMPLETE_FIXTURE}{line}\n");
    let mut expected = lines;
    expected.push(next.clone());
    assert_eq!(records_from_raw(Some(&raw)).unwrap(), expected);
    // A complete record may still follow a change record.
    let mut after = next.clone();
    after["revision"] = json!(7);
    after["predecessor"] = json!({"goalId": next["goalId"], "revision": 6});
    let object = after.as_object_mut().unwrap();
    object.remove("eventSha256");
    object.remove("previousEventSha256");
    let after = sealed(after, Some(&next));
    let raw = format!("{raw}{after}\n");
    expected.push(after);
    assert_eq!(records_from_raw(Some(&raw)).unwrap(), expected);
}

#[test]
fn a_change_record_must_name_its_previous_record_and_rebuild_the_sealed_record() {
    let records = records_from_raw(Some(COMPLETE_FIXTURE)).unwrap();
    let first = serde_json::to_string(&records[0]).unwrap();
    let change = stored(&records[1], Some(&records[0]));
    assert_eq!(change["kind"], CHANGE_KIND);
    let read = |line: &Value| records_from_raw(Some(&format!("{first}\n{line}\n")));
    assert_eq!(read(&change).unwrap(), records[..2].to_vec());
    let altered = |edit: &dyn Fn(&mut Value)| {
        let mut line = change.clone();
        edit(&mut line);
        line
    };
    let refused = [
        altered(&|line| line["base"] = json!(sha(11))),
        altered(&|line| line["version"] = json!(2)),
        altered(&|line| line["extra"] = json!(true)),
        altered(&|line| line["changes"] = json!({})),
        altered(&|line| line["changes"] = json!([["move", ["goal"], "x"]])),
        altered(&|line| line["changes"] = json!([["set", ["closure", "missing", "x"], 1]])),
        altered(&|line| line["changes"] = json!([["copy", ["goal"], ["nowhere"]]])),
        altered(&|line| line["changes"] = json!([["del", ["nowhere"]]])),
        // A changed value no longer rebuilds the sealed record.
        altered(&|line| {
            line["changes"]
                .as_array_mut()
                .unwrap()
                .push(json!(["set", ["goal"], "changed"]))
        }),
        altered(&|line| line["changes"] = json!([])),
    ];
    for line in refused {
        assert!(read(&line).is_err(), "{line}");
    }
    // A change record cannot open a journal.
    assert!(records_from_raw(Some(&format!("{change}\n"))).is_err());
}

#[test]
#[ignore = "run alone by the native and affected verification recipes"]
fn recovery_reads_a_complete_journal_past_the_former_16_mib_bound() {
    let root = crate::test_root::temp("journal-form-recovery");
    let mut records = vec![r55_shaped()];
    let mut raw = format!("{}\n", records[0]);
    while raw.len() < 18_000_000 {
        let next = revise(records.last().unwrap(), records.len() - 1);
        raw.push_str(&format!("{next}\n"));
        records.push(next);
    }
    let path = root.join(crate::project::layout_types::state_namespace());
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("session-goal.jsonl"), &raw).unwrap();
    let diagnostic = crate::session_goal::recovery_diagnostic::start();
    let started = std::time::Instant::now();
    let first = read_for_recovery(&root);
    let elapsed = started.elapsed();
    let snapshot = diagnostic.finish();
    eprintln!(
        "recovery_diagnostic call=first fixture_records={} fixture_bytes={} reader_elapsed={:?} result={:?} top_level_residual={:?} nested_totals_not_additive=true snapshot={:?}",
        records.len(),
        raw.len(),
        elapsed,
        first.as_ref().map(|record| record.is_some()),
        elapsed.saturating_sub(snapshot.top_level()),
        snapshot
    );
    if !matches!(&first, Ok(Some(_))) {
        let started = std::time::Instant::now();
        let diagnostic = read_for_recovery(&root);
        eprintln!(
            "diagnostic second read_for_recovery {:?}, result {:?}",
            started.elapsed(),
            diagnostic.as_ref().map(|record| record.is_some())
        );
    }
    let probe = std::env::var_os("EXITBIND_RECOVERY_STAGE_PROBE").is_some();
    if !probe || matches!(&first, Ok(Some(_))) {
        assert_eq!(
            first.as_ref().unwrap().as_ref().unwrap(),
            records.last().unwrap()
        );
    }

    // Exercise native selector -> owner -> bounded recovery as one snapshot,
    // not just the journal reader. The fixture's ordinary Work history must
    // remain readable even though it is ineligible for owner correction.
    let base = root.join("private");
    crate::project::portability::create_private_directory(&base).unwrap();
    let key = "a".repeat(64);
    let session = crate::session_goal::native::Session {
        host: "claude",
        key: key.clone(),
        selector_key: key.clone(),
        root: base.join(format!("session-{key}")),
    };
    crate::project::portability::create_private_directory(&session.root).unwrap();
    let state = session
        .root
        .join(crate::project::layout_types::state_namespace());
    crate::project::portability::create_private_directory(&state).unwrap();
    let mut owner = json!({"kind":"native_session_goal_owner","protocol":1,
        "host":"claude","sessionKey":key,"ownerProjectId":"fixture",
        "ownerIdentitySha256":"b".repeat(64)});
    owner["sha256"] = json!(crate::evidence::hash::value(&owner));
    std::fs::write(session.root.join("owner.json"), owner.to_string()).unwrap();
    std::fs::write(state.join("session-goal.jsonl"), &raw).unwrap();
    let snapshot = probe_owner_snapshot(&session, probe, 1);
    if !probe || matches!(&snapshot, Ok(Some(_))) {
        let snapshot = snapshot.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(snapshot.latest.as_ref(), records.last());
        let display = crate::session_goal::display::recovery_metadata(
            &session,
            snapshot.latest.as_ref(),
            None,
            "now",
        )
        .unwrap();
        assert_eq!(display["goalId"], "R55");
        assert_eq!(display["state"], "open");
        assert!(display.get("requirements").is_none());
    }
    let mut marker = json!({"kind":"native_session_goal_owner","protocol":2,
        "host":"claude","sessionKey":session.key,"original":owner,
        "previousOwnerRecordSha256":owner["sha256"],"baseDecisionSha256":null,
        "pending":null,"request":null});
    marker["sha256"] = json!(crate::evidence::hash::value(&marker));
    std::fs::write(session.root.join("owner.json"), marker.to_string()).unwrap();
    let corrected_protocol = probe_owner_snapshot(&session, probe, 2);
    first.unwrap().unwrap();
    snapshot.unwrap().unwrap();
    assert_eq!(
        corrected_protocol.unwrap().unwrap().latest.as_ref(),
        records.last()
    );
}

fn probe_owner_snapshot(
    session: &crate::session_goal::native::Session,
    enabled: bool,
    protocol: usize,
) -> Result<Option<crate::session_goal::native::RecoverySnapshot>, String> {
    let trace = enabled.then(crate::session_goal::recovery_diagnostic::start);
    let started = std::time::Instant::now();
    let result = session.recovery_snapshot(crate::session_goal::native::Access::ReadExisting);
    let elapsed = started.elapsed();
    if let Some(trace) = trace {
        eprintln!(
            "recovery_owner_probe protocol={protocol} elapsed_ns={} result={:?} snapshot={:?}",
            elapsed.as_nanos(),
            result.as_ref().map(Option::is_some),
            trace.finish()
        );
    }
    result
}

#[test]
fn failed_first_recovery_remains_decisive_after_a_successful_second_read() {
    let root = crate::test_root::temp("journal-form-first-failure");
    let directory = root.join(crate::project::layout_types::state_namespace());
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("session-goal.jsonl");
    std::fs::write(&path, b"{invalid\n").unwrap();
    let diagnostic = crate::session_goal::recovery_diagnostic::start();
    let first = read_for_recovery(&root);
    let snapshot = diagnostic.finish();
    assert!(first.is_err());
    assert_eq!(snapshot.input_bytes, 9);
    assert_eq!(snapshot.attempted_records, 1);
    assert_eq!(snapshot.completed_records, 0);

    std::fs::write(&path, COMPLETE_FIXTURE).unwrap();
    assert!(matches!(read_for_recovery(&root), Ok(Some(_))));
    let failed_as_before = std::panic::catch_unwind(|| first.unwrap().unwrap());
    assert!(failed_as_before.is_err());
}

#[test]
fn recovery_record_limit_does_not_change_exact_goal_reads() {
    let root = crate::test_root::temp("goal-read-unbounded-record-count");
    let directory = root.join(crate::project::layout_types::state_namespace());
    std::fs::create_dir_all(&directory).unwrap();
    let mut previous: Value =
        serde_json::from_str(COMPLETE_FIXTURE.lines().next().unwrap()).unwrap();
    let mut raw = format!("{previous}\n");
    for _ in 1..=4096 {
        let revision = previous["revision"].as_u64().unwrap();
        let mut next = previous.clone();
        next.as_object_mut().unwrap().remove("eventSha256");
        next["revision"] = json!(revision + 1);
        next["predecessor"] = json!({"goalId":previous["goalId"],"revision":revision});
        next["successorOf"] = Value::Null;
        let next = sealed(next, Some(&previous));
        raw.push_str(&format!("{}\n", stored(&next, Some(&previous))));
        previous = next;
    }
    std::fs::write(directory.join("session-goal.jsonl"), raw).unwrap();
    assert_eq!(
        crate::session_goal::read(&root).unwrap().as_ref(),
        Some(&previous)
    );
    let error = read_for_recovery(&root).unwrap_err();
    assert!(error.contains("4096 physical records"), "{error}");

    let mut budget = crate::run::inputs::ResumeInputBudget::new();
    let error = crate::run::inputs::with_resume_budget(&mut budget, |_| {
        crate::session_goal::read(&root).unwrap_err()
    });
    assert!(error.contains("4096 physical records"), "{error}");
    assert_eq!(
        budget.limited_reason(),
        Some("goal_history_record_limit_exceeded")
    );

    // Leaving the read-only observation scope restores the ordinary writer:
    // it reads the full retained history and appends the next sealed record.
    let loaded = observation_loaded(&root, &root);
    let appended = crate::session_goal::mutate(&root, &loaded, |prior| {
        let prior = prior.expect("the complete Goal history remains available");
        let mut next = prior.clone();
        let revision = prior["revision"].as_u64().unwrap();
        next.as_object_mut().unwrap().remove("eventSha256");
        next["revision"] = json!(revision + 1);
        next["predecessor"] = json!({"goalId": prior["goalId"], "revision": revision});
        next["successorOf"] = Value::Null;
        Ok(sealed(next, Some(prior)))
    })
    .unwrap();
    assert_eq!(
        appended["revision"],
        previous["revision"].as_u64().unwrap() + 1
    );
    assert_eq!(
        crate::session_goal::read(&root).unwrap().as_ref(),
        Some(&appended)
    );
}

#[test]
fn journey_observation_retains_prior_membership_and_marks_overlimit_unavailable() {
    use crate::session_goal::{display, journey, native};

    let root = crate::test_root::temp("journey-history-observation");
    let project = root.join("project");
    let state = project.join(".exitbind");
    std::fs::create_dir_all(&state).unwrap();
    let loaded = observation_loaded(&project, &state);
    let private = root.join("private");
    crate::project::portability::create_private_directory(&private).unwrap();
    let (host, identity) = native::current_identity()
        .unwrap()
        .unwrap_or(("codex", "history-observation-fixture".to_owned()));
    let key = native::session_key(host, &identity);
    let session = native::Session {
        host,
        key: key.clone(),
        selector_key: key.clone(),
        root: private.join(format!("session-{key}")),
    };
    crate::project::portability::create_private_directory(&session.root).unwrap();
    let session_state = session.root.join(".exitbind");
    crate::project::portability::create_private_directory(&session_state).unwrap();
    let scope = native::scope_for(&loaded, session.clone(), true).unwrap();
    assert!(scope.owner_matches);
    let journal = session_state.join("session-goal.jsonl");
    std::fs::write(&journal, COMPLETE_FIXTURE).unwrap();
    let records = records_from_raw(Some(COMPLETE_FIXTURE)).unwrap();
    let prior = &records[0];
    assert_ne!(prior["eventSha256"], records.last().unwrap()["eventSha256"]);
    let _session_guard = native::scoped_callback_session(session.clone()).unwrap();
    let mut budget = crate::run::inputs::ResumeInputBudget::new();
    crate::run::inputs::with_resume_budget(&mut budget, |budget| {
        // An earlier validated event remains a member of this full history.
        let prior_readiness =
            journey::readiness_for_record_with_access(&loaded, prior, native::Access::ReadExisting)
                .unwrap();
        assert!(prior_readiness.is_some());

        // A changed history on the later observation exceeds the physical
        // limit. The progress helper intentionally drops its Err, so the
        // request-level marker must still suppress fresh display progress.
        std::fs::write(&journal, "{}\n".repeat(4097)).unwrap();
        assert!(journey::progress_for_record_readonly(Some(&loaded), prior).is_none());
        assert_eq!(
            budget.limited_reason(),
            Some("goal_history_record_limit_exceeded")
        );
        std::fs::write(&journal, COMPLETE_FIXTURE).unwrap();
        let display = display::build(
            &loaded,
            &session.root,
            display::Journal::Session,
            host,
            "now",
        )
        .unwrap();
        assert_eq!(display["state"], "open");
        assert_eq!(display["currentReadiness"]["state"], "unknown");
        assert!(display.get("requirements").is_none());
        assert!(display.get("met").is_none());
    });
    let mut byte_budget = crate::run::inputs::ResumeInputBudget::new();
    crate::run::inputs::with_resume_budget(&mut byte_budget, |budget| {
        std::fs::File::create(&journal)
            .unwrap()
            .set_len(64 * 1024 * 1024 + 1)
            .unwrap();
        assert!(journey::progress_for_record_readonly(Some(&loaded), prior).is_none());
        assert!(budget.limited_reason().is_some());
    });
    std::fs::write(&journal, COMPLETE_FIXTURE).unwrap();
    assert_eq!(
        crate::session_goal::read(&session.root).unwrap().as_ref(),
        records.last()
    );
}
