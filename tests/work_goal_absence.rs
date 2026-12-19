//! Optional native Goal absence is distinct from damaged or expected context.
mod support;

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Output, Stdio},
};

fn invoke(root: &Path, args: &[&str], session: Option<&str>) -> Value {
    let mut command = support::git_topology::command(env!("CARGO_BIN_EXE_exitbind"));
    support::git_topology::isolate(&mut command);
    if let Some(session) = session {
        command.env("CODEX_THREAD_ID", session);
    }
    let output = command
        .current_dir(root)
        .env("EXITBIND_SESSION_GOALS_DIR", root.join("sessions"))
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn project(label: &str) -> support::TempRoot {
    let root = support::temp(label);
    support::git_topology::repository(&root);
    fs::write(
        root.join("README.md"),
        "A governed task without a session Goal\n",
    )
    .unwrap();
    invoke(
        &root,
        &[
            "setup",
            "--mode",
            "portable",
            "--root",
            ".",
            "--worker-observe",
            "README.md",
            "--worker-write",
            "none",
            "--worker-commands",
            "true",
            "--json",
            "--apply",
        ],
        None,
    );
    root
}

fn r73_run(root: &Path, selectors: &[(&str, &str)], argv: &[String], input: &[u8]) -> Output {
    let mut command = support::git_topology::command(&argv[0]);
    command
        .current_dir(root)
        .env(
            "EXITBIND_SESSION_GOALS_DIR",
            root.join(".exitbind/r73-sessions"),
        )
        .args(&argv[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in selectors {
        command.env(name, value);
    }
    let mut child = command.spawn().unwrap();
    if let Err(error) = child.stdin.take().unwrap().write_all(input) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
    child.wait_with_output().unwrap()
}

fn r73_call(root: &Path, selectors: &[(&str, &str)], args: &[&str], input: &[u8]) -> Output {
    let mut argv = vec![env!("CARGO_BIN_EXE_exitbind").to_owned()];
    argv.extend(args.iter().map(|arg| (*arg).to_owned()));
    r73_run(root, selectors, &argv, input)
}

fn r73_json(root: &Path, selectors: &[(&str, &str)], args: &[&str]) -> Value {
    let output = r73_call(root, selectors, args, b"");
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn r73_emitted(root: &Path, selectors: &[(&str, &str)], form: &Value, input: &[u8]) -> Output {
    let argv: Vec<_> = form["command"]["argv"]
        .as_array()
        .expect("complete emitted argv")
        .iter()
        .map(|part| match part.as_str().expect("string argument") {
            "<REASON>" => "R73 fixture scope".to_owned(),
            "<OPERATION>" => "R73 fixture operation".to_owned(),
            other => other.to_owned(),
        })
        .collect();
    assert!(argv.iter().all(|arg| !arg.starts_with('<')), "{argv:?}");
    r73_run(root, selectors, &argv, input)
}

fn r73_companion(root: &Path, work: &str, suffix: &str) -> PathBuf {
    root.join(format!(
        ".exitbind/runs/work-{}{suffix}",
        work.strip_prefix("smw_").unwrap()
    ))
}

fn r73_session_root(root: &Path, identity: &str) -> PathBuf {
    let canonical = format!(
        "{{\"host\":\"codex\",\"identity\":{}}}",
        serde_json::to_string(identity).unwrap()
    );
    let key = format!("{:x}", Sha256::digest(canonical.as_bytes()));
    root.join(".exitbind/r73-sessions")
        .join(format!("session-{key}"))
}

fn r73_begin(root: &Path, selectors: &[(&str, &str)]) -> String {
    r73_json(
        root,
        selectors,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "Complete the R73 fixture Work",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--json",
        ],
    )["work"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[cfg(unix)]
#[test]
fn r73_unbound_work_binding_survives_codex_selector_conflict() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    const PARENT: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r73-parent"),
        ("CODEX_SESSION_ID", "r73-parent"),
    ];
    const CHILD: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r73-child"),
        ("CODEX_SESSION_ID", "r73-parent"),
    ];
    let root = project("r73-unbound");
    let work = r73_begin(&root, PARENT);
    let proof = r73_companion(&root, &work, ".no-native-admission.json");
    let marker = r73_companion(&root, &work, ".no-native-admission.commit");
    assert!(proof.is_file(), "plain start must record positive evidence");
    assert!(marker.is_file(), "a synced proof must have a commit marker");
    assert_eq!(fs::metadata(&marker).unwrap().len(), 0);
    let proof_text = fs::read_to_string(&proof).unwrap();
    assert!(!proof_text.contains("r73-parent"));
    assert!(!proof_text.contains("r73-child"));

    let no_selector_work = r73_begin(&root, &[]);
    assert!(r73_companion(&root, &no_selector_work, ".no-native-admission.json").is_file());
    let no_selector = r73_json(&root, &[], &["work", "detail", &no_selector_work, "--json"]);
    let no_selector_child = r73_json(
        &root,
        CHILD,
        &["work", "detail", &no_selector_work, "--json"],
    );
    assert_eq!(no_selector["binding"], no_selector_child["binding"]);

    // Safely empty existing roots are as conclusive as missing roots.
    let store = root.join(".exitbind/r73-sessions");
    for path in [
        store.clone(),
        r73_session_root(&root, "r73-parent"),
        r73_session_root(&root, "r73-child"),
    ] {
        fs::create_dir_all(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let parent = r73_json(&root, PARENT, &["work", "detail", &work, "--json"]);
    let child = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(parent["binding"], child["binding"]);
    assert_eq!(parent["sections"]["tasks"], child["sections"]["tasks"]);
    assert_eq!(child["sections"]["tasks"]["overall"], "not_requested");

    // A fully written proof without its commit marker can result from an
    // interrupted or failed sync. It must not qualify as positive evidence.
    let retained_marker = root.join(".exitbind/r73-retained-commit-marker");
    fs::rename(&marker, &retained_marker).unwrap();
    assert_eq!(fs::read_to_string(&proof).unwrap(), proof_text);
    let missing = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(missing["sections"]["tasks"]["overall"], "unavailable");
    assert_ne!(missing["binding"], child["binding"]);

    // An unsafe alias, a nonempty file and a multiply linked file must not be
    // interpreted as this Work's successfully published empty marker.
    symlink(&proof, &marker).unwrap();
    let unsafe_marker = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(unsafe_marker["sections"]["tasks"]["overall"], "unavailable");
    fs::remove_file(&marker).unwrap();
    fs::write(&marker, b"not an empty commit marker").unwrap();
    let nonempty = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(nonempty["sections"]["tasks"]["overall"], "unavailable");
    fs::remove_file(&marker).unwrap();
    fs::hard_link(&retained_marker, &marker).unwrap();
    let linked = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(linked["sections"]["tasks"]["overall"], "unavailable");
    fs::remove_file(&marker).unwrap();
    fs::rename(&retained_marker, &marker).unwrap();
    let restored = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(restored["binding"], child["binding"]);

    let ledger = root.join(format!(".exitbind/runs/work-{}.jsonl", &work[4..]));
    let before_conflicts = fs::read(&ledger).unwrap();
    for selectors in [
        vec![
            ("CODEX_THREAD_ID", " bad-selector"),
            ("CODEX_SESSION_ID", "r73-parent"),
        ],
        vec![
            ("CODEX_THREAD_ID", "r73-child"),
            ("CODEX_SESSION_ID", "r73-parent"),
            ("CLAUDE_CODE_SESSION_ID", "another-host"),
        ],
    ] {
        let invalid = r73_json(&root, &selectors, &["work", "detail", &work, "--json"]);
        assert_eq!(invalid["sections"]["tasks"]["overall"], "unavailable");
        if selectors
            .iter()
            .any(|(key, _)| *key == "CLAUDE_CODE_SESSION_ID")
        {
            assert_eq!(invalid["effectiveAction"]["state"], "blocked");
            assert_eq!(
                invalid["effectiveAction"]["blocker"]["code"],
                "native_selector_conflict"
            );
            assert!(invalid["effectiveAction"]["choices"]
                .as_array()
                .unwrap()
                .is_empty());
        }
        assert_eq!(fs::read(&ledger).unwrap(), before_conflicts);
    }
    let corrupt_owner = r73_session_root(&root, "r73-child").join("owner.json");
    fs::write(&corrupt_owner, b"malformed owner").unwrap();
    let invalid = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(invalid["sections"]["tasks"]["overall"], "unavailable");
    fs::remove_file(corrupt_owner).unwrap();

    // A conflicting selector is still not usable for a direct Goal command.
    let direct = r73_call(&root, CHILD, &["goal", "status", "--json"], b"");
    assert!(!direct.status.success(), "{direct:?}");

    let scoped = parent["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .expect("current Lead form");
    let applied = r73_emitted(&root, CHILD, scoped, b"Fixture scope.\n");
    assert!(applied.status.success(), "{applied:?}");

    let parent = r73_json(&root, PARENT, &["work", "detail", &work, "--json"]);
    let child = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(parent["binding"], child["binding"]);
    let permit = r73_emitted(&root, CHILD, &parent["actionForms"]["beforeEditing"], b"");
    assert!(permit.status.success(), "{permit:?}");
    let permit: Value = serde_json::from_slice(&permit.stdout).unwrap();
    assert_eq!(permit["allowed"], true);

    let current = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    let returned = current["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "completed")
        .expect("current Worker form")
        .clone();
    r73_json(
        &root,
        PARENT,
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "r73-later-goal",
            "--goal",
            "R73 private parent goal",
            "--obligation",
            "Keep its content out of conflicting Work detail",
            "--json",
        ],
    );
    let unavailable = r73_json(&root, CHILD, &["work", "detail", &work, "--json"]);
    assert_eq!(unavailable["sections"]["tasks"]["overall"], "unavailable");
    assert!(!unavailable.to_string().contains("R73 private parent goal"));
    let refused = r73_emitted(&root, CHILD, &returned, b"Fixture result.\n");
    assert!(!refused.status.success(), "stale form ran: {refused:?}");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("binding"));
}

#[cfg(unix)]
#[test]
fn r73_legacy_or_pending_work_cannot_infer_goal_absence() {
    const OWNER: &[(&str, &str)] = &[("CODEX_THREAD_ID", "r73-owner")];
    const EMPTY: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r73-empty-child"),
        ("CODEX_SESSION_ID", "r73-empty-parent"),
    ];
    let root = project("r73-pending");
    r73_json(
        &root,
        OWNER,
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "r73-parent-goal",
            "--goal",
            "R73 pending private goal",
            "--obligation",
            "Retain its pending admission",
            "--json",
        ],
    );
    let work = r73_begin(&root, OWNER);
    let proof = r73_companion(&root, &work, ".no-native-admission.json");
    assert!(
        !proof.exists(),
        "an admitted start cannot have absence evidence"
    );

    // Reconstruct the exact interrupted admission before companion creation.
    let journal = r73_session_root(&root, "r73-owner").join(".exitbind/session-goal.jsonl");
    let history = support::goal_journal::records(&journal);
    let admitted = history
        .iter()
        .position(|record| {
            record["journeyAdmissions"].as_array().is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item["work"].as_str() == Some(work.as_str()))
            })
        })
        .expect("the real start had a prior admission");
    support::goal_journal::write(&journal, &history[..=admitted]);
    fs::remove_file(r73_companion(&root, &work, ".session-goal.json")).unwrap();
    let pending = r73_json(&root, EMPTY, &["work", "detail", &work, "--json"]);
    assert_eq!(pending["sections"]["tasks"]["overall"], "unavailable");
    assert_eq!(
        pending["sections"]["tasks"]["decomposition"]["reason"],
        "native_session_goal_context_invalid"
    );
    assert!(!pending.to_string().contains("R73 pending private goal"));

    // An older unbound Work has no proof either; a different Work's proof
    // cannot be copied over its exact start and accepted as its own.
    let legacy = r73_begin(&root, &[("CODEX_THREAD_ID", "r73-empty-parent")]);
    let legacy_proof = r73_companion(&root, &legacy, ".no-native-admission.json");
    let legacy_marker = r73_companion(&root, &legacy, ".no-native-admission.commit");
    let other_proof = fs::read(&legacy_proof).unwrap();
    let other_marker = fs::read(&legacy_marker).unwrap();
    assert!(other_marker.is_empty());
    fs::remove_file(&legacy_proof).unwrap();
    // A marker without its exact proof is also insufficient.
    let absent = r73_json(&root, EMPTY, &["work", "detail", &legacy, "--json"]);
    assert_eq!(absent["sections"]["tasks"]["overall"], "unavailable");
    assert_eq!(absent["effectiveAction"]["state"], "blocked");
    assert_eq!(
        absent["effectiveAction"]["blocker"]["code"],
        "native_selector_conflict"
    );
    fs::remove_file(&legacy_marker).unwrap();
    fs::write(&proof, other_proof).unwrap();
    fs::write(
        r73_companion(&root, &work, ".no-native-admission.commit"),
        other_marker,
    )
    .unwrap();
    let copied = r73_json(&root, EMPTY, &["work", "detail", &work, "--json"]);
    assert_eq!(copied["sections"]["tasks"]["overall"], "unavailable");
}

#[test]
fn conflicting_codex_selectors_refuse_new_goal_bound_work_effects() {
    const OWNER: &[(&str, &str)] = &[("CODEX_THREAD_ID", "r74-owner")];
    const CONFLICT: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r74-child"),
        ("CODEX_SESSION_ID", "r74-owner"),
    ];
    const MIXED: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r74-owner"),
        ("CLAUDE_CODE_SESSION_ID", "r74-other-host"),
    ];
    const MALFORMED_EXTRA: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r74-child"),
        ("CODEX_SESSION_ID", "r74-owner"),
        ("CLAUDE_CODE_SESSION_ID", " invalid"),
    ];
    const MIXED_MALFORMED: &[(&str, &str)] = &[
        ("CODEX_THREAD_ID", "r74-owner"),
        ("CODEX_SESSION_ID", " invalid"),
        ("CLAUDE_CODE_SESSION_ID", "r74-other-host"),
    ];
    let root = project("r74-goal-selector-conflict");
    r73_json(
        &root,
        OWNER,
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "r74-fixture",
            "--goal",
            "Private fixture goal",
            "--obligation",
            "Keep its goal context bound",
            "--json",
        ],
    );
    let work = r73_begin(&root, OWNER);
    let lead = r73_json(&root, OWNER, &["work", "detail", &work, "--json"]);
    let scope = lead["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    assert!(r73_emitted(&root, OWNER, scope, b"scope").status.success());
    let worker = r73_json(&root, OWNER, &["work", "detail", &work, "--json"]);
    let assignment = worker["recipient"]["assignment"].as_str().unwrap();
    let ledger = root.join(format!(".exitbind/runs/work-{}.jsonl", &work[4..]));
    let before = fs::read(&ledger).unwrap();

    let blocked = r73_json(&root, CONFLICT, &["work", "detail", &work, "--json"]);
    assert_eq!(blocked["sections"]["tasks"]["overall"], "unavailable");
    assert!(!blocked.to_string().contains("Private fixture goal"));
    for field in ["role", "agent", "assignment"] {
        assert_eq!(blocked["recipient"][field], worker["recipient"][field]);
    }
    assert_eq!(
        blocked["recipientContext"]["profile"]["sha256"],
        worker["recipientContext"]["profile"]["sha256"]
    );
    assert_eq!(
        blocked["sections"]["evidence"]["items"],
        worker["sections"]["evidence"]["items"]
    );
    assert_eq!(blocked["effectiveAction"]["state"], "blocked");
    assert_eq!(
        blocked["effectiveAction"]["blocker"]["code"],
        "native_selector_conflict"
    );
    assert!(blocked["effectiveAction"]["beforeEditing"].is_null());
    let mixed = r73_json(&root, MIXED, &["work", "detail", &work, "--json"]);
    assert_eq!(mixed["sections"]["tasks"]["overall"], "unavailable");
    assert!(!mixed.to_string().contains("Private fixture goal"));
    assert_eq!(mixed["effectiveAction"]["state"], "blocked");
    assert_eq!(
        mixed["effectiveAction"]["blocker"]["code"],
        "native_selector_conflict"
    );
    assert!(mixed["effectiveAction"]["beforeEditing"].is_null());
    assert!(mixed["effectiveAction"]["choices"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        mixed["recipient"]["assignment"],
        worker["recipient"]["assignment"]
    );
    let mixed_goal = r73_call(&root, MIXED, &["goal", "status", "--json"], b"");
    assert!(!mixed_goal.status.success());
    let mixed_error: Value = serde_json::from_slice(&mixed_goal.stdout).unwrap();
    assert_eq!(mixed_error.as_object().unwrap().len(), 1);
    assert_eq!(
        mixed_error["error"],
        "conflicting native host session selectors are present"
    );
    assert_eq!(fs::read(&ledger).unwrap(), before);
    for (selectors, request) in [
        (MIXED, "r74-mixed-refusal"),
        (MALFORMED_EXTRA, "r74-malformed-extra-refusal"),
        (MIXED_MALFORMED, "r74-mixed-malformed-refusal"),
    ] {
        let current = r73_json(&root, selectors, &["work", "detail", &work, "--json"]);
        assert_eq!(current["effectiveAction"]["state"], "blocked");
        assert_eq!(
            current["effectiveAction"]["blocker"]["code"],
            "native_selector_conflict"
        );
        assert!(current["effectiveAction"]["beforeEditing"].is_null());
        let refused = r73_call(
            &root,
            selectors,
            &[
                "work",
                "permit",
                &work,
                assignment,
                "--operation",
                "fixture edit",
                "--request-id",
                request,
            ],
            b"",
        );
        assert!(!refused.status.success());
        assert_eq!(fs::read(&ledger).unwrap(), before);
    }
    let strict_goal = r73_call(&root, MALFORMED_EXTRA, &["goal", "status", "--json"], b"");
    assert!(!strict_goal.status.success());
    let strict_error: Value = serde_json::from_slice(&strict_goal.stdout).unwrap();
    assert_eq!(strict_error.as_object().unwrap().len(), 1);
    assert_eq!(
        strict_error["error"],
        "CLAUDE_CODE_SESSION_ID is invalid; native Goal lookup was declined"
    );
    let malformed_only = r73_json(
        &root,
        &[("CODEX_THREAD_ID", " invalid")],
        &["work", "detail", &work, "--json"],
    );
    assert_eq!(malformed_only["effectiveAction"]["state"], "action");
    assert_eq!(fs::read(&ledger).unwrap(), before);
    let refused = r73_call(
        &root,
        CONFLICT,
        &[
            "work",
            "permit",
            &work,
            assignment,
            "--operation",
            "fixture edit",
            "--request-id",
            "r74-conflicting-permit",
        ],
        b"",
    );
    assert!(!refused.status.success());
    assert_eq!(fs::read(&ledger).unwrap(), before);

    let complete = r73_call(
        &root,
        OWNER,
        &[
            "work",
            "return",
            &work,
            assignment,
            "--outcome",
            "completed",
        ],
        b"worker result",
    );
    assert!(complete.status.success(), "{complete:?}");
    let before_check = fs::read(&ledger).unwrap();
    let refused = r73_call(&root, CONFLICT, &["work", "check", &work], b"");
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("no check was launched"));
    assert_eq!(fs::read(&ledger).unwrap(), before_check);
    let checked = r73_call(&root, OWNER, &["work", "check", &work], b"");
    assert!(checked.status.success(), "{checked:?}");
    let checked_bytes = fs::read(&ledger).unwrap();
    let replay = r73_call(&root, CONFLICT, &["work", "check", &work], b"");
    assert!(replay.status.success(), "{replay:?}");
    assert_eq!(fs::read(&ledger).unwrap(), checked_bytes);

    let reviewer = r73_json(&root, OWNER, &["work", "next", &work, "--full", "--json"]);
    let reviewed = r73_call(
        &root,
        OWNER,
        &[
            "work",
            "return",
            &work,
            reviewer["next"]["assignment"].as_str().unwrap(),
            "--outcome",
            "approved",
        ],
        b"reviewed",
    );
    assert!(reviewed.status.success(), "{reviewed:?}");
    let lead = r73_json(&root, OWNER, &["work", "next", &work, "--full", "--json"]);
    let accepted = r73_call(
        &root,
        OWNER,
        &[
            "work",
            "return",
            &work,
            lead["next"]["assignment"].as_str().unwrap(),
            "--outcome",
            "accepted",
        ],
        b"accepted",
    );
    assert!(accepted.status.success(), "{accepted:?}");
    let terminal = r73_json(&root, CONFLICT, &["work", "detail", &work, "--json"]);
    assert_eq!(terminal["effectiveAction"]["exists"], false);
    assert_eq!(terminal["effectiveAction"]["state"], "done");

    let standalone = r73_json(
        &root,
        OWNER,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "standalone fixture",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--standalone",
            "--json",
        ],
    );
    let standalone_work = standalone["work"].as_str().unwrap();
    // The explicit flag does not prove absence while a native Goal exists.
    assert!(!r73_companion(&root, standalone_work, ".no-native-admission.json").exists());
    assert!(!r73_companion(&root, standalone_work, ".no-native-admission.commit").exists());
    let valid = r73_json(&root, OWNER, &["work", "detail", standalone_work, "--json"]);
    assert_eq!(valid["effectiveAction"]["state"], "action");
    let scope = valid["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    let standalone_ledger = r73_companion(&root, standalone_work, ".jsonl");
    let before = fs::read(&standalone_ledger).unwrap();
    for selectors in [CONFLICT, MIXED] {
        let detail = r73_json(
            &root,
            selectors,
            &["work", "detail", standalone_work, "--json"],
        );
        assert_eq!(detail["effectiveAction"]["state"], "blocked");
        assert_eq!(
            detail["effectiveAction"]["blocker"]["code"],
            "native_selector_conflict"
        );
        assert!(detail["effectiveAction"]["choices"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(!r73_emitted(&root, selectors, scope, b"standalone scope")
            .status
            .success());
        assert_eq!(fs::read(&standalone_ledger).unwrap(), before);
    }
    assert!(r73_emitted(&root, OWNER, scope, b"standalone scope")
        .status
        .success());

    // A separate start with positively observed empty Goal storage records
    // the proof required for the existing Codex-conflict exception.
    let empty_root = project("r74-standalone-proven-empty");
    let proven = r73_json(
        &empty_root,
        OWNER,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "proven standalone fixture",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--standalone",
            "--json",
        ],
    );
    let proven_work = proven["work"].as_str().unwrap();
    assert!(r73_companion(&empty_root, proven_work, ".no-native-admission.json").is_file());
    assert!(r73_companion(&empty_root, proven_work, ".no-native-admission.commit").is_file());
    let valid = r73_json(
        &empty_root,
        OWNER,
        &["work", "detail", proven_work, "--json"],
    );
    let conflict = r73_json(
        &empty_root,
        CONFLICT,
        &["work", "detail", proven_work, "--json"],
    );
    assert_eq!(valid["effectiveAction"]["state"], "action");
    assert_eq!(conflict["effectiveAction"]["state"], "action");
    assert_eq!(conflict["sections"]["tasks"]["overall"], "not_requested");
    assert_eq!(conflict["binding"], valid["binding"]);
    let mixed = r73_json(
        &empty_root,
        MIXED,
        &["work", "detail", proven_work, "--json"],
    );
    assert_eq!(mixed["effectiveAction"]["state"], "blocked");
    assert_eq!(
        mixed["effectiveAction"]["blocker"]["code"],
        "native_selector_conflict"
    );
    let scope = conflict["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    let ledger = r73_companion(&empty_root, proven_work, ".jsonl");
    let before = fs::read(&ledger).unwrap();
    assert!(
        !r73_emitted(&empty_root, MIXED, scope, b"proven standalone scope")
            .status
            .success()
    );
    assert_eq!(fs::read(&ledger).unwrap(), before);
    assert!(
        r73_emitted(&empty_root, CONFLICT, scope, b"proven standalone scope")
            .status
            .success()
    );
}

#[test]
fn genuine_optional_absence_does_not_emit_a_failure_banner() {
    for session in [None, Some("unincorporated-session")] {
        let root = project("optional-goal-absence");
        let started = invoke(
            &root,
            &[
                "work",
                "begin",
                "change",
                "--goal",
                "Deliver the scoped result",
                "--check-command",
                "true",
                "--review-policy",
                "required",
                "--detail",
            ],
            session,
        );
        let progress = &started["sections"]["tasks"];
        assert_eq!(progress["overall"], "not_requested");
        assert_eq!(
            progress["decomposition"]["reason"],
            "native_session_goal_not_requested"
        );
        assert!(!progress["systemText"]
            .as_str()
            .unwrap()
            .contains("UNAVAILABLE"));
        assert_eq!(progress["resultReadiness"]["state"], "IN_PROGRESS");
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn malformed_native_selector_remains_diagnosable() {
    let root = project("optional-goal-invalid-selector");
    let started = invoke(
        &root,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "Deliver the scoped result",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--detail",
        ],
        Some(" invalid-session"),
    );
    let progress = &started["sections"]["tasks"];
    assert_eq!(progress["overall"], "unavailable");
    assert_eq!(
        progress["decomposition"]["reason"],
        "native_session_goal_context_invalid"
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn local_work_view_survives_unreadable_ambient_session_history() {
    let root = project("local-goal-ambient-history");
    let started = invoke(
        &root,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "Deliver the scoped result",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--json",
        ],
        None,
    );
    let work = started["work"].as_str().unwrap();
    invoke(
        &root,
        &[
            "goal",
            "incorporate",
            "--project",
            "--goal-id",
            work,
            "--goal",
            "The local goal",
            "--obligation",
            "Complete the scoped result",
            "--json",
        ],
        None,
    );
    let session = Some("local-goal-ambient-history");
    invoke(
        &root,
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "separate-native-goal",
            "--goal",
            "A separate ambient native Goal",
            "--obligation",
            "Retain the native Goal",
            "--json",
        ],
        session,
    );
    let before = invoke(&root, &["work", "detail", work, "--json"], session);
    assert_eq!(before["sections"]["tasks"]["goal"], "The local goal");
    assert!(before["sections"]["tasks"]
        .get("journeyCompletion")
        .is_none());
    let before_next = invoke(&root, &["work", "next", work, "--json"], session);

    // Display storage can coexist with the native session's hashed directory.
    fs::create_dir_all(root.join("sessions/display")).unwrap();
    let sessions: Vec<_> = fs::read_dir(root.join("sessions"))
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name();
            let key = name.to_str()?.strip_prefix("session-")?;
            if key.len() != 64
                || !key
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                || !entry.file_type().unwrap().is_dir()
            {
                return None;
            }
            let path = entry.path();
            let owner: Value =
                serde_json::from_slice(&fs::read(path.join("owner.json")).ok()?).ok()?;
            (owner["kind"] == "native_session_goal_owner"
                && owner["host"] == "codex"
                && owner["sessionKey"] == key)
                .then_some(path)
        })
        .collect();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    let history = sessions[0].join(".exitbind/session-goal.jsonl");
    fs::write(&history, b"invalid disposable session goal history\n").unwrap();

    let after = invoke(&root, &["work", "detail", work, "--json"], session);
    assert_eq!(after["valid"], true);
    assert_eq!(after["complete"], true);
    assert_eq!(after["sections"]["tasks"], before["sections"]["tasks"]);
    let after_next = invoke(&root, &["work", "next", work, "--json"], session);
    assert_eq!(
        after_next["next"]["assignment"],
        before_next["next"]["assignment"]
    );
    assert_eq!(
        fs::read(history).unwrap(),
        b"invalid disposable session goal history\n"
    );
    fs::remove_dir_all(root).unwrap();
}
