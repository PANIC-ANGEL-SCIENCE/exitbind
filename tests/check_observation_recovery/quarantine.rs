//! Actual CLI admissions and returns on controlled journals. Only the old
//! unknown failure below is synthetic; it does not attest process termination.
use super::*;
use sha2::{Digest, Sha256};
#[path = "quarantine/followup.rs"]
mod followup;
#[path = "quarantine/foreign_session_goal.rs"]
mod foreign_session_goal;

const FROZEN: &[u8] = b"Frozen verification subject; no implementation mutation.\n";
const REASON: &str = "Preserve the old unknown and permit one separate verification";
const REQUEST: &str = "controlled-quarantine-once";
const OPERATION_MAX_BYTES: usize = 4096;
const OBSERVER: &[u8] = b"controlled-observer-v1";
const FIXTURE_UID: u64 = 1000;

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn assert_reservation_writer_bounds(f: &Fixture, work: &str, marker_protocol: u64) -> PathBuf {
    let token = work.strip_prefix("smw_").unwrap();
    assert_eq!(token.len(), 64);
    let path = f
        .root
        .join(format!(".exitbind/runs/quarantine-{token}.intent.json"));
    let bytes = fs::read(&path).unwrap();
    let intent: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(intent["protocol"], 1);
    assert_eq!(intent["identity"], token);
    assert_eq!(intent["work"], work);
    assert_eq!(
        intent["ledger"],
        format!(".exitbind/runs/work-{token}.jsonl")
    );
    for name in ["identity", "requestSha256", "startIntentSha256"] {
        let digest = intent[name].as_str().unwrap();
        assert_eq!(digest.len(), 64);
        assert!(digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    }
    let expected_bytes = if marker_protocol == 3 {
        assert_eq!(intent["associationMode"], "work_only");
        assert_eq!(intent.as_object().unwrap().len(), 7);
        472
    } else {
        assert!(matches!(marker_protocol, 1 | 2));
        assert!(intent.get("associationMode").is_none());
        assert_eq!(intent.as_object().unwrap().len(), 6);
        442
    };
    assert_eq!(bytes, serde_json::to_vec(&intent).unwrap());
    assert_eq!(bytes.len(), expected_bytes);
    eprintln!(
        "marker protocol {marker_protocol}: writer reservation {} bytes",
        bytes.len()
    );
    path
}

struct Case {
    f: Fixture,
    old: String,
    original_member: String,
    feature: String,
    feature_config: PathBuf,
    owner_config: PathBuf,
    old_bytes: Vec<u8>,
}

impl Case {
    fn new() -> Self {
        Self::with_distinct_owner(true)
    }
    fn with_distinct_owner(distinct: bool) -> Self {
        Self::with_options(distinct, false)
    }
    fn with_options(distinct: bool, descendant: bool) -> Self {
        Self::with_verification_command(distinct, descendant, "exec sh checker.sh")
    }
    fn with_owned_outputs(distinct: bool) -> Self {
        Self::build(distinct, false, "exec sh verify.sh", true)
    }
    fn with_verification_command(
        distinct: bool,
        descendant: bool,
        verification_command: &str,
    ) -> Self {
        Self::build(distinct, descendant, verification_command, false)
    }
    fn build(
        distinct: bool,
        descendant: bool,
        verification_command: &str,
        preparation: bool,
    ) -> Self {
        Self::build_with_origin(
            distinct,
            descendant,
            verification_command,
            preparation,
            false,
        )
    }
    fn build_with_origin(
        distinct: bool,
        descendant: bool,
        verification_command: &str,
        preparation: bool,
        reported: bool,
    ) -> Self {
        Self::build_with_context(
            distinct,
            descendant,
            verification_command,
            preparation,
            reported,
            true,
        )
    }
    fn build_with_context(
        distinct: bool,
        descendant: bool,
        verification_command: &str,
        preparation: bool,
        reported: bool,
        native_goal: bool,
    ) -> Self {
        Self::build_with_feature_mode(
            distinct,
            descendant,
            verification_command,
            preparation,
            reported,
            native_goal,
            false,
        )
    }
    fn build_with_feature_mode(
        distinct: bool,
        descendant: bool,
        verification_command: &str,
        preparation: bool,
        reported: bool,
        native_goal: bool,
        standalone_feature: bool,
    ) -> Self {
        assert!(native_goal || (!distinct && !descendant));
        // Verification preparation freezes checker sources at Work start. A
        // marker file lets the same unchanged checker fail differently on the
        // second observation instead of rewriting its bytes.
        let script = if preparation {
            "if [ -f trigger-events ]; then mv .exitbind/runs .exitbind/runs-retained; printf unavailable > .exitbind/runs; printf captured; exit 0; fi; exit 7\n"
        } else {
            "exit 7\n"
        };
        let mut f = Fixture::new(script);
        select_fixture_contract(&f);
        if preparation {
            f.enable_owned_outputs();
        }
        if native_goal {
            f.native_session = Some(format!(
                "quarantine-{}",
                f.root.file_name().unwrap().to_string_lossy()
            ));
        }
        let owner_root = f.root.join(".exitbind/goal-owner");
        let owner_config = if distinct {
            fs::create_dir(&owner_root).unwrap();
            let init = support::git_topology::command(env!("CARGO_BIN_EXE_exitbind"))
                .args(["init", "--mode", "portable", "--root"])
                .arg(&owner_root)
                .arg("--skip-skills")
                .output()
                .unwrap();
            assert!(init.status.success(), "{init:?}");
            owner_root.join("exitbind.json")
        } else {
            f.root.join("exitbind.json")
        };
        if native_goal {
            let incorporated = call_config(
                &f,
                &owner_config,
                &[
                    "goal",
                    "incorporate",
                    "--goal-id",
                    "original-quarantine-goal",
                    "--goal",
                    "Preserve all original outcomes and unknown evidence",
                    "--none-applicable",
                    "findings,blockers,decisions,externalActions",
                    "--json",
                ],
                b"",
            );
            assert!(incorporated.status.success(), "{incorporated:?}");
        }
        let feature_config = f.root.join("feature.json");
        let mut configuration = fs::read(f.root.join("exitbind.json")).unwrap();
        configuration.push(b'\n');
        fs::write(&feature_config, configuration).unwrap();
        let basis = json!({"version":1,"constraints":["Keep old unknown uncredited"],
            "openZones":[],"decisiveCases":["Exact separate verification only"]})
        .to_string();
        let old = if descendant {
            legacy_successor(&f)
        } else {
            f.begin()
        };
        let original_member = if native_goal {
            let owner_status = call_config(&f, &owner_config, &["goal", "status", "--json"], b"");
            assert!(owner_status.status.success(), "{owner_status:?}");
            value(&owner_status)["journeyMembers"][0]["work"]
                .as_str()
                .unwrap()
                .to_owned()
        } else {
            old.clone()
        };
        assert_eq!(old != original_member, descendant);
        // Match legacy journals that already retain earlier observed failures.
        // Only the final unresolved admission is quarantined.
        let prior = f.call(&["work", "check", &old, "--timeout-ms", "2000"], b"");
        assert!(!prior.status.success(), "{prior:?}");
        assert_eq!(
            f.events(&old)
                .iter()
                .filter(|e| e["action"] == "check")
                .count(),
            1
        );
        let lead = f.next(&old);
        let worker = f.give(&old, &lead, "rework")["next"].clone();
        if preparation {
            fs::write(f.root.join("trigger-events"), b"second observation\n").unwrap();
        } else {
            fs::write(f.root.join("checker.sh"), "mv .exitbind/runs .exitbind/runs-retained; printf unavailable > .exitbind/runs; printf captured; exit 0\n").unwrap();
        }
        f.give(&old, &worker, "completed");
        let failed = f.call(&["work", "check", &old, "--timeout-ms", "2000"], b"");
        assert!(!failed.status.success(), "{failed:?}");
        let failure = value(&failed);
        assert_eq!(failure["durableFailureRecorded"], false);
        fs::remove_file(f.root.join(".exitbind/runs")).unwrap();
        fs::rename(
            f.root.join(".exitbind/runs-retained"),
            f.root.join(".exitbind/runs"),
        )
        .unwrap();
        let events = f.events(&old);
        let head = events.last().unwrap();
        assert_eq!(head["action"], "check_observation");
        if reported {
            let (_, decision) = super::lost_caller::preview(&f, &old);
            let report = super::lost_caller::apply(&f, &old, &decision);
            assert!(report.status.success(), "{report:?}");
        } else {
            let mut facts = failure["observation"].clone();
            facts["termination"] = json!("unknown");
            facts["groupEnded"] = json!(false);
            facts["cleanupErrorCount"] = json!(1);
            let mut unknown = json!({"version":8,"kind":"run","producer":head["producer"],
                "action":"check_observation_failed","runId":head["runId"],
                "observation":{"admissionEventSha256":head["eventSha256"],"facts":facts},
                "previousEventSha256":head["eventSha256"],"timestamp":head["timestamp"]});
            rehash(&mut unknown);
            let mut bytes = fs::read(f.ledger(&old)).unwrap();
            bytes.extend(serde_json::to_vec(&unknown).unwrap());
            bytes.push(b'\n');
            fs::write(f.ledger(&old), &bytes).unwrap();
        }
        let lead = f.next(&old);
        f.give(&old, &lead, "blocked");
        let bytes = fs::read(f.ledger(&old)).unwrap();
        let current = f.ok(
            &[
                "run",
                "inspect",
                &format!(".exitbind/runs/work-{}.jsonl", &old[4..]),
                "--json",
            ],
            b"",
        );
        assert_eq!(current["status"], "blocked");
        assert_eq!(
            current["checkObservation"]["state"],
            if reported { "reported_lost" } else { "failed" }
        );
        if reported {
            let diagnostic = f.ok(&["work", "recover-check", &old, "--json"], b"");
            assert_eq!(diagnostic["status"], "historical_reported_lost_caller");
            assert_eq!(diagnostic["execution"], "unknown");
            assert_eq!(diagnostic["checkRecorded"], false);
        }
        // Prepare the new frozen source before the feature plan is checked.
        // Owned outputs freeze the old Work's checker sources, so its checker
        // stays byte-identical and the verification uses a separate command.
        if preparation {
            fs::write(f.root.join("verify.sh"), "exit 0\n").unwrap();
        } else {
            fs::write(f.root.join("checker.sh"), "exit 0\n").unwrap();
        }
        fs::write(f.root.join(".exitbind/frozen-subject.txt"), FROZEN).unwrap();
        let mut case = Self {
            f,
            old,
            original_member,
            feature: String::new(),
            feature_config,
            owner_config,
            old_bytes: bytes,
        };
        fs::write(case.f.root.join("fail-checker.sh"), "exit 7\n").unwrap();
        let mut begin_args = vec![
            "work",
            "begin",
            "change",
            "--goal",
            "Review the separate immutable verification plan",
            "--check-command",
            "exec true",
            "--review-policy",
            "required",
        ];
        if standalone_feature {
            begin_args.push("--standalone");
        }
        let begin = case.config_call(&begin_args, b"");
        assert!(begin.status.success(), "{begin:?}");
        let started = value(&begin);
        case.feature = started["work"].as_str().unwrap().into();
        let worker = case.config_return(&started["next"], "scoped", b"Scoped isolation plan")
            ["next"]
            .clone();
        let inspection = case.config_call(
            &[
                "run",
                "inspect",
                &format!(".exitbind/runs/work-{}.jsonl", &case.feature[4..]),
                "--json",
            ],
            b"",
        );
        assert!(inspection.status.success(), "{inspection:?}");
        let inputs = value(&inspection)["inputsSha256"].clone();
        assert!(inputs.as_str().is_some());
        let report = json!({"kind":"quarantine-verification-plan","protocol":1,
            "plan":{"environment":{"kind":"controlled-local-check",
                    "executorUid":FIXTURE_UID,"observerSha256":digest(OBSERVER),
                    "freshParent":case.f.root.join("fresh-parent").to_string_lossy(),
                    "inputManifest":case.f.root.join("fixture-manifest.json").to_string_lossy(),
                    "inputManifestSha256":digest(b"fixture input manifest")},
                "effectInventory":{"write":"none","scope":"fixture only"},
                "artifactSha256":digest(FROZEN),"inputsSha256":inputs,
                "basis":serde_json::from_str::<Value>(&basis).unwrap(),
                "command":verification_command}});
        case.config_return(&worker, "completed", &serde_json::to_vec(&report).unwrap());
        case
    }

    fn config_call(&self, args: &[&str], body: &[u8]) -> Output {
        call_config(&self.f, &self.feature_config, args, body)
    }
    fn owner_ok(&self, args: &[&str]) -> Value {
        let output = call_config(&self.f, &self.owner_config, args, b"");
        assert!(output.status.success(), "{output:?}");
        value(&output)
    }

    fn config_return(&self, next: &Value, outcome: &str, body: &[u8]) -> Value {
        let output = self.config_call(
            &[
                "work",
                "return",
                &self.feature,
                next["assignment"].as_str().unwrap(),
                "--outcome",
                outcome,
            ],
            body,
        );
        assert!(output.status.success(), "{output:?}");
        value(&output)
    }
}

#[test]
#[ignore = "requires an independently pinned pre-group recovery executable"]
fn old_goal_bound_quarantine_cannot_reserve_against_v2_recovery() {
    let old_binary =
        std::env::var("EXITBIND_TEST_PREVIOUS_EXECUTABLE").expect("set the previous executable");
    let expected = std::env::var("EXITBIND_TEST_PREVIOUS_SHA256").expect("set its verified digest");
    assert_eq!(digest(&fs::read(&old_binary).unwrap()), expected);
    let case = Case::new();
    case.accept_feature();
    let source_config = case.f.root.join("exitbind.json");
    let recovery = case.owner_ok(&[
        "goal",
        "recover",
        "--source-config",
        source_config.to_str().unwrap(),
        "--upsert-group",
        "--request-id",
        "old-quarantine-group",
        "--reason",
        "Keep the exact original source group",
        "--json",
    ]);
    let applied = case.f.emitted(&json!({"argv": recovery["applyArgv"]}), b"");
    assert!(applied.status.success(), "{applied:?}");
    let preview = case.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let preview = value(&preview);
    let apply = if preview["applyArgv"].is_array() {
        &preview["applyArgv"]
    } else {
        &preview["apply"]
    };
    let mut argv = apply.as_array().expect("exact apply argv").clone();
    argv[0] = json!(old_binary);
    let goals = case.f.root.join(".exitbind/native-goals");
    let session = fs::read_dir(goals)
        .unwrap()
        .map(|item| item.unwrap().path())
        .find(|path| path.join(".exitbind/session-goal.jsonl").is_file())
        .unwrap();
    let journal = session.join(".exitbind/session-goal.jsonl");
    let before_goal = fs::read(&journal).unwrap();
    let before_old = case.f.events(&case.old);
    let reservation = case.f.root.join(format!(
        ".exitbind/runs/quarantine-{}.intent.json",
        &case.old[4..]
    ));
    assert!(!reservation.exists());
    let output = case.f.emitted(&json!({"argv": argv}), b"");
    assert!(
        !output.status.success(),
        "an old producer must not reserve Goal-bound verification through v2 recovery"
    );
    assert!(!reservation.exists());
    assert_eq!(fs::read(journal).unwrap(), before_goal);
    assert_eq!(case.f.events(&case.old), before_old);
}

fn legacy_successor(f: &Fixture) -> String {
    let original_config = f.root.join("original-source.json");
    let mut bytes = fs::read(f.root.join("exitbind.json")).unwrap();
    bytes.extend(b"\n\n");
    fs::write(&original_config, bytes).unwrap();
    let started = call_config(
        f,
        &original_config,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "repair the checker",
            "--check-command",
            "exec sh checker.sh",
            "--review-policy",
            "required",
        ],
        b"",
    );
    assert!(started.status.success(), "{started:?}");
    let started = value(&started);
    let original = started["work"].as_str().unwrap();
    let scoped = call_config(
        f,
        &original_config,
        &[
            "work",
            "return",
            original,
            started["next"]["assignment"].as_str().unwrap(),
            "--outcome",
            "scoped",
        ],
        b"Keep original Goal membership",
    );
    assert!(scoped.status.success(), "{scoped:?}");
    let scoped = value(&scoped);
    let blocked = call_config(
        f,
        &original_config,
        &[
            "work",
            "return",
            original,
            scoped["next"]["assignment"].as_str().unwrap(),
            "--outcome",
            "blocked",
        ],
        b"Exact same-goal successor needed",
    );
    assert!(blocked.status.success(), "{blocked:?}");
    let ledger = format!(
        ".exitbind/runs/work-{}.jsonl",
        digest(f.root.to_str().unwrap().as_bytes())
    );
    let superseded = f.ok(
        &[
            "run",
            "supersede",
            &format!(".exitbind/runs/work-{}.jsonl", &original[4..]),
            "--workflow",
            "change",
            "--goal",
            "repair the checker",
            "--ledger",
            &ledger,
            "--check-command",
            "exec sh checker.sh",
            "--review-policy",
            "required",
            "--json",
        ],
        b"",
    );
    let successor = superseded["work"].as_str().unwrap();
    let lead = f.next(successor);
    let worker = f.give(successor, &lead, "scoped")["next"].clone();
    f.give(successor, &worker, "completed");
    assert!(f.events(successor)[0].get("basis").is_none());
    successor.to_owned()
}

fn call_config(f: &Fixture, config: &std::path::Path, args: &[&str], body: &[u8]) -> Output {
    let mut command = support::git_topology::command(env!("CARGO_BIN_EXE_exitbind"));
    command
        .current_dir(&f.root)
        .args(args)
        .arg("--config")
        .arg(config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    f.native_environment(&mut command);
    let mut child = command.spawn().unwrap();
    // A command may refuse and exit before reading stdin; its output is still asserted.
    if let Err(error) = child.stdin.take().unwrap().write_all(body) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    child.wait_with_output().unwrap()
}

impl Case {
    fn accept_feature(&self) {
        let check = self.config_call(
            &["work", "check", &self.feature, "--timeout-ms", "2000"],
            b"",
        );
        assert!(check.status.success(), "{check:?}");
        let output = self.config_call(&["work", "next", &self.feature, "--full"], b"");
        assert!(output.status.success(), "{output:?}");
        let reviewer = value(&output)["next"].clone();
        assert_eq!(reviewer["role"], "reviewer");
        let lead =
            self.config_return(&reviewer, "approved", b"Reviewed exact plan")["next"].clone();
        self.config_return(&lead, "accepted", b"Accepted exact plan");
    }

    fn preview(&self, request: &str) -> Output {
        self.preview_with_owner(request, true)
    }
    fn preview_with_owner(&self, request: &str, explicit_owner: bool) -> Output {
        self.preview_mode(request, explicit_owner, false)
    }
    fn preview_work_only(&self, request: &str) -> Output {
        self.preview_mode(request, false, true)
    }
    fn preview_mode(&self, request: &str, explicit_owner: bool, work_only: bool) -> Output {
        let detail = self.f.ok(&["work", "detail", &self.old, "--json"], b"");
        let mut args = vec![
            "work",
            "quarantine",
            &self.old,
            "--feature-config",
            self.feature_config.to_str().unwrap(),
            "--feature-work",
            &self.feature,
            "--artifact-root",
            "state",
            "--artifact",
            ".exitbind/frozen-subject.txt",
            "--request-id",
            request,
            "--reason",
            REASON,
            "--current-binding",
            detail["actionForms"]["binding"].as_str().unwrap(),
            "--json",
        ];
        if explicit_owner {
            args.extend(["--owner-config", self.owner_config.to_str().unwrap()]);
        }
        if work_only {
            args.push("--work-only");
        }
        self.f.call(&args, b"")
    }

    fn apply(&self, preview: &Value) -> Output {
        let argv = if preview["applyArgv"].is_array() {
            &preview["applyArgv"]
        } else {
            &preview["apply"]
        };
        assert!(
            argv.is_array(),
            "producer did not emit apply argv: {preview}"
        );
        self.f.emitted(&json!({"argv":argv}), b"")
    }

    fn return_frozen(&self, work: &str) {
        let lead = self.f.next(work);
        assert_eq!(lead["role"], "lead");
        let worker = self.f.give(work, &lead, "scoped")["next"].clone();
        self.f.ok(
            &[
                "work",
                "return",
                work,
                worker["assignment"].as_str().unwrap(),
                "--outcome",
                "completed",
            ],
            FROZEN,
        );
    }
}

#[test]
fn quarantine_default_owner_remains_supported_and_foreign_owner_refuses() {
    let c = Case::with_distinct_owner(false);
    c.accept_feature();
    let preview = c.preview_with_owner(REQUEST, false);
    assert!(preview.status.success(), "{preview:?}");
    assert!(c.apply(&value(&preview)).status.success());

    let distinct = Case::new();
    distinct.accept_feature();
    assert!(!distinct.preview_with_owner(REQUEST, false).status.success());
    assert_eq!(
        fs::read(distinct.f.ledger(&distinct.old)).unwrap(),
        distinct.old_bytes
    );
}

#[test]
fn quarantine_refuses_active_admission_and_known_ended_failure_without_new_credit() {
    let c = Case::new();
    c.accept_feature();
    let mut events = c.f.events(&c.old);
    let blocked = events.pop().unwrap();
    assert_eq!(blocked["action"], "submit");
    assert_eq!(blocked["outcome"], "blocked");
    let failure = events.pop().unwrap();
    assert_eq!(failure["action"], "check_observation_failed");
    let active = events
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(c.f.ledger(&c.old), &active).unwrap();
    assert!(!c.preview(REQUEST).status.success());
    assert_eq!(fs::read_to_string(c.f.ledger(&c.old)).unwrap(), active);
    let mut ended = failure;
    ended["observation"]["facts"]["termination"] = json!("ended");
    ended["observation"]["facts"]["groupEnded"] = json!(true);
    ended["observation"]["facts"]["captureReadersEnded"] = json!(true);
    ended["observation"]["facts"]["cleanupErrorCount"] = json!(0);
    rehash(&mut ended);
    events.push(ended);
    let ended = events
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(c.f.ledger(&c.old), &ended).unwrap();
    assert!(!c.preview(REQUEST).status.success());
    assert_eq!(fs::read_to_string(c.f.ledger(&c.old)).unwrap(), ended);
    fs::write(c.f.ledger(&c.old), &c.old_bytes).unwrap();
}

#[test]
fn quarantine_requires_accepted_current_plan_and_preview_has_no_start_effect() {
    let c = Case::new();
    let refused = c.preview(REQUEST);
    assert!(!refused.status.success(), "{refused:?}");
    c.accept_feature();
    let before = fs::read_dir(c.f.root.join(".exitbind/runs"))
        .unwrap()
        .count();
    let preview = c.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    assert_eq!(
        fs::read_dir(c.f.root.join(".exitbind/runs"))
            .unwrap()
            .count(),
        before
    );
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    fs::write(c.f.root.join("checker.sh"), "exit 7\n").unwrap();
    assert!(!c.preview(REQUEST).status.success());
    assert!(!c.apply(&value(&preview)).status.success());
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
}

#[test]
fn quarantine_round_trips_realistic_long_command_through_fresh_lifecycle() {
    let prefix = "exec sh checker.sh #";
    let command = format!("{prefix}{}", "x".repeat(328 - prefix.len()));
    assert_eq!(command.len(), 328);
    let c = Case::with_verification_command(true, false, &command);
    c.accept_feature();
    let preview = c.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let applied = c.apply(&value(&preview));
    assert!(applied.status.success(), "{applied:?}");
    let work = value(&applied)["work"].as_str().unwrap().to_owned();
    let start = c.f.events(&work).remove(0);
    assert_eq!(
        start["quarantineVerification"]["verification"]["operation"],
        command
    );
    c.return_frozen(&work);
    c.f.ok(&["work", "check", &work, "--timeout-ms", "2000"], b"");
    let reviewer = c.f.next(&work);
    assert_eq!(reviewer["role"], "reviewer");
    let lead = c.f.give(&work, &reviewer, "approved")["next"].clone();
    c.f.give(&work, &lead, "accepted");
    assert_eq!(c.f.next(&work)["status"], "accepted");
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
}

#[test]
fn quarantine_refuses_overlong_plan_operation_before_start() {
    let prefix = "exec sh checker.sh #";
    let command = format!(
        "{prefix}{}",
        "x".repeat(OPERATION_MAX_BYTES + 1 - prefix.len())
    );
    let c = Case::with_verification_command(true, false, &command);
    c.accept_feature();
    let before = fs::read_dir(c.f.root.join(".exitbind/runs"))
        .unwrap()
        .count();
    let refused = c.preview(REQUEST);
    assert!(!refused.status.success(), "{refused:?}");
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(
        output.contains("verification.operation exceeds the 4096-byte limit"),
        "{output}"
    );
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    assert_eq!(
        fs::read_dir(c.f.root.join(".exitbind/runs"))
            .unwrap()
            .count(),
        before
    );
}

#[test]
fn quarantine_starts_once_preserves_old_unknown_and_requires_fresh_observed_review() {
    exercise_quarantine_lifecycle(Case::new());
    exercise_quarantine_lifecycle(Case::with_options(true, true));
}

#[test]
fn goal_quarantine_preserves_unknown_after_explicit_group_recovery() {
    let c = Case::new();
    let source_config = c.f.root.join("exitbind.json");
    let recovery = c.owner_ok(&[
        "goal",
        "recover",
        "--source-config",
        source_config.to_str().unwrap(),
        "--upsert-group",
        "--request-id",
        "quarantine-group",
        "--reason",
        "Keep the original source Work and its unknown observation",
        "--json",
    ]);
    let applied = c.f.emitted(&json!({"argv": recovery["applyArgv"]}), b"");
    assert!(applied.status.success(), "{applied:?}");
    exercise_quarantine_lifecycle(c);
}

fn group_fixture_call(c: &Case, config: &std::path::Path, args: &[&str], body: &[u8]) -> Value {
    let output = call_config(&c.f, config, args, body);
    assert!(output.status.success(), "{args:?}: {output:?}");
    value(&output)
}

fn group_fixture_return(
    c: &Case,
    config: &std::path::Path,
    work: &str,
    next: &Value,
    outcome: &str,
) -> Value {
    group_fixture_call(
        c,
        config,
        &[
            "work",
            "return",
            work,
            next["assignment"].as_str().unwrap(),
            "--outcome",
            outcome,
        ],
        b"Independent fixture evidence",
    )
}

fn group_fixture_accept(c: &Case, config: &std::path::Path, work: &str) {
    let next = group_fixture_call(c, config, &["work", "next", work, "--full"], b"");
    let worker = group_fixture_return(c, config, work, &next["next"], "scoped");
    group_fixture_return(c, config, work, &worker["next"], "completed");
    group_fixture_call(
        c,
        config,
        &["work", "check", work, "--timeout-ms", "2000"],
        b"",
    );
    let reviewer = group_fixture_call(c, config, &["work", "next", work, "--full"], b"");
    assert_eq!(reviewer["next"]["role"], "reviewer");
    let lead = group_fixture_return(c, config, work, &reviewer["next"], "approved");
    group_fixture_return(c, config, work, &lead["next"], "accepted");
}

fn group_fixture_begin(
    c: &Case,
    config: &std::path::Path,
    goal: &str,
    integration: bool,
) -> String {
    let mut args = vec![
        "work",
        "begin",
        "change",
        "--goal",
        goal,
        "--check-command",
        "exec sh checker.sh",
        "--review-policy",
        "required",
    ];
    if integration {
        args.extend(["--artifact", "checker.sh", "--journey-integration"]);
    }
    group_fixture_call(c, config, &args, b"")["work"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn group_fixture_select(c: &Case, config: &std::path::Path, request: &str) {
    let preview = c.owner_ok(&[
        "goal",
        "recover",
        "--source-config",
        config.to_str().unwrap(),
        "--upsert-group",
        "--request-id",
        request,
        "--reason",
        "Keep this exact foreign project and its members",
        "--json",
    ]);
    let applied = c.f.emitted(&json!({"argv":preview["applyArgv"]}), b"");
    assert!(applied.status.success(), "{applied:?}");
}

#[test]
fn two_integrated_foreign_groups_and_goal_quarantine_preserve_the_unknown() {
    let c =
        Case::build_with_feature_mode(true, false, "exec sh checker.sh", false, false, true, true);
    c.owner_ok(&[
        "goal",
        "incorporate",
        "--goal-id",
        "original-quarantine-goal",
        "--goal",
        "Preserve all original outcomes and unknown evidence",
        "--none-applicable",
        "obligations",
        "--json",
    ]);
    let ci = Fixture::new("exit 0\n");
    let host = Fixture::new("exit 0\n");
    let ci_config = ci.root.join("exitbind.json");
    let host_config = host.root.join("exitbind.json");
    let source_config = c.f.root.join("exitbind.json");
    let ci_work = group_fixture_begin(&c, &ci_config, "Accept CI evidence", false);
    group_fixture_accept(&c, &ci_config, &ci_work);
    let host_goal = "Accept the exact same-Goal Host successor";
    let original = group_fixture_begin(&c, &host_config, host_goal, false);
    let lead = group_fixture_call(
        &c,
        &host_config,
        &["work", "next", &original, "--full"],
        b"",
    );
    let worker = group_fixture_return(&c, &host_config, &original, &lead["next"], "scoped");
    group_fixture_return(&c, &host_config, &original, &worker["next"], "blocked");
    let original_ledger = host
        .root
        .join(format!(".exitbind/runs/work-{}.jsonl", &original[4..]));
    let original_bytes = fs::read(&original_ledger).unwrap();
    let successor_ledger = format!(".exitbind/runs/work-{}.jsonl", "d".repeat(64));
    let successor = group_fixture_call(
        &c,
        &host_config,
        &[
            "run",
            "supersede",
            &format!(".exitbind/runs/work-{}.jsonl", &original[4..]),
            "--workflow",
            "change",
            "--goal",
            host_goal,
            "--ledger",
            &successor_ledger,
            "--check-command",
            "exec sh checker.sh",
            "--review-policy",
            "required",
            "--json",
        ],
        b"",
    )["work"]
        .as_str()
        .unwrap()
        .to_owned();
    group_fixture_accept(&c, &host_config, &successor);
    c.accept_feature();
    group_fixture_select(&c, &ci_config, "compose-ci");
    group_fixture_select(&c, &host_config, "compose-host");
    group_fixture_select(&c, &source_config, "compose-unknown-source");
    for (config, label) in [
        (&ci_config, "Integrate CI"),
        (&host_config, "Integrate Host"),
    ] {
        let integration = group_fixture_begin(&c, config, label, true);
        group_fixture_accept(&c, config, &integration);
    }
    let before = c.owner_ok(&["goal", "status", "--json"]);
    let completion = &before["goalProgress"]["journeyCompletion"];
    let unresolved = completion["unresolved"].as_array().unwrap();
    assert_eq!(completion["state"], "blocked", "{completion}");
    assert!(
        unresolved.iter().any(|item| item["work"] == c.old),
        "{completion}"
    );
    assert!(
        !unresolved
            .iter()
            .any(|item| item["work"] == ci_work || item["work"] == original),
        "{completion}"
    );
    let close = call_config(
        &c.f,
        &c.owner_config,
        &[
            "goal",
            "close",
            "--direct",
            "--goal-id",
            "original-quarantine-goal",
            "--json",
        ],
        b"",
    );
    assert!(
        !close.status.success(),
        "unknown Source must block direct close"
    );
    assert!(
        value(&close)["error"]
            .as_str()
            .is_some_and(|error| error.contains("native session journey is not ready to close")),
        "closure must refuse the unresolved journey rather than an unrelated category: {close:?}"
    );
    assert_eq!(
        c.owner_ok(&["goal", "status", "--json"])["eventSha256"],
        before["eventSha256"]
    );

    let preview = c.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let admitted = c.apply(&value(&preview));
    assert!(admitted.status.success(), "{admitted:?}");
    let verification = value(&admitted)["work"].as_str().unwrap().to_owned();
    c.return_frozen(&verification);
    c.f.ok(
        &["work", "check", &verification, "--timeout-ms", "2000"],
        b"",
    );
    let reviewer = c.f.next(&verification);
    let lead = c.f.give(&verification, &reviewer, "approved")["next"].clone();
    c.f.give(&verification, &lead, "accepted");
    // Admission creates a genuine new member. Refresh the Source selection and
    // both integrations against that shared membership before using them.
    group_fixture_select(&c, &source_config, "compose-source-after-verification");
    let mut ci_integration = String::new();
    for (config, label) in [(&ci_config, "Refresh CI"), (&host_config, "Refresh Host")] {
        let integration = group_fixture_begin(&c, config, label, true);
        group_fixture_accept(&c, config, &integration);
        if config == &ci_config {
            ci_integration = integration;
        }
    }
    let goal = c.owner_ok(&[
        "goal",
        "quarantine",
        &c.old,
        "--source-config",
        source_config.to_str().unwrap(),
        "--verification-work",
        &verification,
        "--request-id",
        REQUEST,
        "--reason",
        REASON,
        "--json",
    ]);
    let recorded = c.apply(&goal);
    assert!(recorded.status.success(), "{recorded:?}");
    assert_eq!(value(&recorded)["residual"], "quarantined_uncredited");
    let status = c.owner_ok(&["goal", "status", "--json"]);
    let completion = &status["goalProgress"]["journeyCompletion"];
    assert_eq!(
        completion["state"], "current",
        "journey completion: {completion}; current readiness: {}",
        status["currentReadiness"]
    );
    assert_eq!(
        completion["members"]["quarantinedUncredited"], 1,
        "{completion}"
    );
    assert_eq!(
        status["nativeGoalRecovery"]["groups"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let members = status["journeyMembers"].as_array().unwrap();
    assert!(members.iter().any(|item| item["work"] == original));
    assert!(!members.iter().any(|item| item["work"] == successor));
    assert_eq!(fs::read(&original_ledger).unwrap(), original_bytes);
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    let closed = c.owner_ok(&[
        "goal",
        "close",
        "--goal-id",
        "original-quarantine-goal",
        "--result-ref",
        &ci_integration,
        "--json",
    ]);
    assert_eq!(closed["closure"]["closed"], true, "{closed}");
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
}

#[cfg(target_os = "linux")]
#[test]
fn reported_lost_origin_survives_separate_one_shot_goal_lifecycle() {
    let c = Case::build_with_origin(true, false, "exec sh checker.sh", false, true);
    assert!(
        !c.preview(REQUEST).status.success(),
        "unaccepted isolation plan must refuse"
    );
    assert_eq!(
        c.f.events(&c.old)
            .iter()
            .filter(|event| event["action"] == "check_observation_caller_lost")
            .count(),
        1
    );
    exercise_quarantine_lifecycle(c);
}

#[cfg(target_os = "linux")]
#[test]
fn work_only_without_a_native_session_preserves_the_original_and_checks_once() {
    let c = Case::build_with_context(false, false, "exec sh checker.sh", false, true, false);
    assert!(c.f.native_session.is_none());
    exercise_work_only(c, false);
}

#[cfg(target_os = "linux")]
#[test]
fn work_only_never_changes_an_existing_goal_or_supplies_goal_relief() {
    let c = Case::build_with_context(true, false, "exec sh checker.sh", false, true, true);
    exercise_work_only(c, true);
}

#[cfg(target_os = "linux")]
fn delivered_return(response: &Value, outcome: &str) -> Vec<String> {
    let action = &response["effectiveAction"];
    let form = action["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| {
            choice["label"] == outcome
                || choice["outcomes"]
                    .as_array()
                    .is_some_and(|outcomes| outcomes.iter().any(|item| item == outcome))
        })
        .expect("the requested outcome is offered");
    let argv: Vec<String> = form["command"]["argv"]
        .as_array()
        .expect("the offered return has complete argv")
        .iter()
        .map(|value| match value.as_str().unwrap() {
            "<OUTCOME>" => outcome.to_owned(),
            "<REASON>" => "Controlled verification result".to_owned(),
            arg => arg.to_owned(),
        })
        .collect();
    assert!(argv
        .iter()
        .any(|arg| arg == action["binding"].as_str().unwrap()));
    let assignment = action["assignment"]
        .as_str()
        .or_else(|| response["actionForms"]["assignment"].as_str())
        .expect("the action identifies its recipient assignment");
    assert!(argv.iter().any(|arg| arg == assignment));
    assert!(argv.iter().all(|arg| !arg.starts_with('<')));
    argv
}

#[cfg(target_os = "linux")]
fn conflicting_recipient(c: &Case, argv: &[String], role: &str, body: &[u8]) -> Output {
    let mut command = support::git_topology::command(&argv[0]);
    command
        .current_dir(&c.f.root)
        .args(&argv[1..])
        .env("CODEX_THREAD_ID", format!("fresh-{role}-thread"))
        .env("CODEX_SESSION_ID", "unrelated-outer-session")
        .env(
            "EXITBIND_SESSION_GOALS_DIR",
            c.f.root.join(".exitbind/native-goals"),
        )
        .env("EXITBIND_NO_UPDATE_CHECK", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    if let Err(error) = child.stdin.take().unwrap().write_all(body) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    child.wait_with_output().unwrap()
}

#[cfg(target_os = "linux")]
fn conflicting_next(c: &Case, work: &str) -> Output {
    let argv = [
        env!("CARGO_BIN_EXE_exitbind"),
        "work",
        "next",
        work,
        "--full",
        "--config",
        "exitbind.json",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect::<Vec<_>>();
    conflicting_recipient(c, &argv, "reader", b"")
}

#[cfg(target_os = "linux")]
#[test]
fn reserved_work_only_forms_work_in_fresh_conflicting_recipient_sessions() {
    let c = Case::build_with_context(true, false, "exec sh checker.sh", false, true, true);
    c.accept_feature();
    let journal = find_named_file(
        &c.f.root.join(".exitbind/native-goals"),
        "session-goal.jsonl",
    )
    .expect("native Goal journal");
    let goal_bytes = fs::read(&journal).unwrap();
    let preview = c.preview_work_only(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let applied = c.apply(&value(&preview));
    assert!(applied.status.success(), "{applied:?}");
    let work = value(&applied)["work"].as_str().unwrap().to_owned();

    let lead_detail = c.f.ok(&["work", "detail", &work, "--json"], b"");
    let stale_lead_form = delivered_return(&lead_detail, "scoped");
    let lead = c.f.next(&work);
    c.f.give(&work, &lead, "scoped");
    let worker = c.f.ok(&["work", "detail", &work, "--json"], b"");
    assert_eq!(worker["recipient"]["role"], "worker");
    assert_eq!(worker["complete"], true);
    assert_eq!(worker["recipientContext"]["available"], true);
    assert_eq!(worker["sections"]["evidence"]["complete"], true);
    let worker_form = delivered_return(&worker, "completed");
    let before = fs::read(c.f.ledger(&work)).unwrap();
    let stale = conflicting_recipient(&c, &stale_lead_form, "worker", b"stale scope");
    assert!(!stale.status.success(), "{stale:?}");
    assert_eq!(fs::read(c.f.ledger(&work)).unwrap(), before);

    let reservation = assert_reservation_writer_bounds(&c.f, &work, 3);
    let held = reservation.with_extension("held");
    fs::rename(&reservation, &held).unwrap();
    let missing = conflicting_next(&c, &work);
    assert!(!missing.status.success(), "{missing:?}");
    fs::rename(&held, &reservation).unwrap();

    let companion = c.f.root.join(format!(
        ".exitbind/runs/work-{}.named-goal-scope.json",
        work.strip_prefix("smw_").unwrap()
    ));
    fs::write(&companion, b"{}\n").unwrap();
    let conflicting_scope = conflicting_next(&c, &work);
    if conflicting_scope.status.success() {
        assert_eq!(
            value(&conflicting_scope)["next"]["blocker"]["code"],
            "native_selector_conflict"
        );
    }
    fs::remove_file(companion).unwrap();
    assert_eq!(fs::read(c.f.ledger(&work)).unwrap(), before);

    let returned = conflicting_recipient(&c, &worker_form, "worker", FROZEN);
    assert!(returned.status.success(), "{returned:?}");
    assert_eq!(value(&returned)["effect"], "recorded");
    let events = c.f.events(&work);
    let workers: Vec<_> = events
        .iter()
        .filter(|event| event["action"] == "submit" && event["role"] == "worker")
        .collect();
    assert_eq!(workers.len(), 1);
    assert_eq!(
        workers[0]["quarantineVerificationAck"]["associationMode"],
        "work_only"
    );

    c.f.ok(&["work", "check", &work, "--timeout-ms", "2000"], b"");
    let reviewer = c.f.ok(&["work", "detail", &work, "--json"], b"");
    assert_eq!(reviewer["recipient"]["role"], "reviewer");
    assert_eq!(reviewer["complete"], true);
    assert!(reviewer["sections"]["evidence"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["kind"] == "check" && item["status"] == "passed"));
    let reviewer_form = delivered_return(&reviewer, "approved");
    let review = conflicting_recipient(&c, &reviewer_form, "reviewer", b"Reviewed frozen evidence");
    assert!(review.status.success(), "{review:?}");
    assert_eq!(value(&review)["effect"], "recorded");
    let lead = c.f.next(&work);
    c.f.give(&work, &lead, "accepted");
    assert_eq!(c.f.next(&work)["status"], "accepted");
    let events = c.f.events(&work);
    assert_eq!(
        events
            .iter()
            .filter(|event| event["action"] == "check")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event["action"] == "submit" && event["role"] == "reviewer")
            .count(),
        1
    );
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    assert_eq!(fs::read(journal).unwrap(), goal_bytes);
}

#[cfg(target_os = "linux")]
#[test]
fn goal_bound_quarantine_still_refuses_a_conflicting_recipient() {
    let c = Case::new();
    c.accept_feature();
    let preview = c.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let applied = c.apply(&value(&preview));
    assert!(applied.status.success(), "{applied:?}");
    let work = value(&applied)["work"].as_str().unwrap().to_owned();
    let lead = c.f.next(&work);
    c.f.give(&work, &lead, "scoped");
    let worker = c.f.ok(&["work", "detail", &work, "--json"], b"");
    let worker_form = delivered_return(&worker, "completed");
    let before = fs::read(c.f.ledger(&work)).unwrap();
    let refused = conflicting_recipient(&c, &worker_form, "worker", FROZEN);
    assert!(!refused.status.success(), "{refused:?}");
    let next = conflicting_next(&c, &work);
    assert!(next.status.success(), "{next:?}");
    assert_eq!(
        value(&next)["next"]["blocker"]["code"],
        "native_selector_conflict"
    );
    assert_eq!(fs::read(c.f.ledger(&work)).unwrap(), before);
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
}

#[cfg(target_os = "linux")]
fn exercise_work_only(c: Case, has_goal: bool) {
    assert!(
        !c.preview_work_only(REQUEST).status.success(),
        "unaccepted plan must refuse"
    );
    c.accept_feature();
    assert!(
        !c.preview_mode(REQUEST, true, true).status.success(),
        "work-only cannot select a Goal owner"
    );
    let feature_source = fs::read(&c.feature_config).unwrap();
    let mut changed: Value = serde_json::from_slice(&feature_source).unwrap();
    changed["orchestration"]["lead"] = json!("worker");
    fs::write(
        &c.feature_config,
        serde_json::to_vec_pretty(&changed).unwrap(),
    )
    .unwrap();
    assert!(
        !c.preview_work_only(REQUEST).status.success(),
        "stale Lead/plan must refuse"
    );
    fs::write(&c.feature_config, feature_source).unwrap();
    let goal_journal = has_goal.then(|| {
        let root = c.f.root.join(".exitbind/native-goals");
        let path = find_named_file(&root, "session-goal.jsonl").expect("native Goal journal");
        let bytes = fs::read(&path).unwrap();
        (path, bytes)
    });
    let goal_bound = has_goal.then(|| {
        let p = c.preview(REQUEST);
        assert!(p.status.success(), "{p:?}");
        value(&p)
    });
    let preview = c.preview_work_only(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let preview = value(&preview);
    assert_eq!(preview["associationMode"], "work_only");
    let applied = c.apply(&preview);
    assert!(applied.status.success(), "{applied:?}");
    let applied = value(&applied);
    let work = applied["work"].as_str().unwrap().to_owned();
    assert_eq!(applied["associationMode"], "work_only");
    assert_eq!(applied["sessionLink"]["state"], "not_requested");
    let work_events = c.f.events(&work);
    let marker = &work_events[0]["quarantineVerification"];
    assert_eq!(marker["protocol"], 3);
    assert_eq!(marker["associationMode"], "work_only");
    assert_eq!(
        marker["predecessor"]["observationOrigin"],
        "configured_lead_reported"
    );
    assert_eq!(marker["allowance"]["checks"], 1);
    assert_eq!(marker["allowance"]["workerMutations"], 0);
    let verification_bytes = fs::read(c.f.ledger(&work)).unwrap();
    let mut stripped = work_events[0].clone();
    stripped["quarantineVerification"]
        .as_object_mut()
        .unwrap()
        .remove("associationMode");
    rehash(&mut stripped);
    let mut stripped_bytes = serde_json::to_vec(&stripped).unwrap();
    stripped_bytes.push(b'\n');
    fs::write(c.f.ledger(&work), stripped_bytes).unwrap();
    assert!(
        !c.f.call(&["work", "detail", &work, "--json"], b"")
            .status
            .success(),
        "marker cannot omit its reserved mode"
    );
    fs::write(c.f.ledger(&work), verification_bytes).unwrap();
    let reservation = assert_reservation_writer_bounds(&c.f, &work, 3);
    let held_reservation = reservation.with_extension("held");
    fs::rename(&reservation, &held_reservation).unwrap();
    assert!(
        !c.f.call(&["work", "detail", &work, "--json"], b"")
            .status
            .success(),
        "work-only reservation cannot be missing"
    );
    fs::rename(&held_reservation, &reservation).unwrap();
    let replay = c.apply(&preview);
    assert!(replay.status.success(), "{replay:?}");
    assert_eq!(value(&replay)["effect"], "no-change");
    if let Some(other) = goal_bound {
        assert!(
            !c.apply(&other).status.success(),
            "mode change must not reserve a second verification"
        );
        let fresh_other = c.preview(REQUEST);
        assert!(fresh_other.status.success(), "{fresh_other:?}");
        let refused = c.apply(&value(&fresh_other));
        assert!(!refused.status.success(), "{refused:?}");
        assert!(
            String::from_utf8_lossy(&refused.stdout)
                .contains("a different quarantine request already reserved"),
            "fresh Goal-bound mode must hit the existing admission reservation: {refused:?}"
        );
    }
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    if let Some((path, bytes)) = &goal_journal {
        assert_eq!(&fs::read(path).unwrap(), bytes);
    }
    c.return_frozen(&work);
    let worker_return =
        c.f.events(&work)
            .into_iter()
            .find(|event| event["action"] == "submit" && event["role"] == "worker")
            .unwrap();
    assert_eq!(
        worker_return["quarantineVerificationAck"]["associationMode"],
        "work_only"
    );
    assert_eq!(
        worker_return["quarantineVerificationAck"]["quarantineProtocol"],
        3
    );
    c.f.ok(&["work", "check", &work, "--timeout-ms", "2000"], b"");
    let reviewer = c.f.next(&work);
    let lead = c.f.give(&work, &reviewer, "approved")["next"].clone();
    c.f.give(&work, &lead, "accepted");
    assert_eq!(c.f.next(&work)["status"], "accepted");
    assert!(!c.f.call(&["work", "check", &work], b"").status.success());
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    if let Some((path, bytes)) = &goal_journal {
        let linked = c.f.call(&["work", "link-session", &work, "--json"], b"");
        assert!(!linked.status.success());
        let goal = call_config(
            &c.f,
            &c.owner_config,
            &[
                "goal",
                "quarantine",
                &c.old,
                "--source-config",
                c.f.root.join("exitbind.json").to_str().unwrap(),
                "--verification-work",
                &work,
                "--request-id",
                REQUEST,
                "--reason",
                REASON,
                "--json",
            ],
            b"",
        );
        assert!(
            !goal.status.success(),
            "work-only must not create Goal residual: {goal:?}"
        );
        assert_eq!(&fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn marked_quarantine_chain_compares_each_recorded_digest_in_its_own_domain() {
    let c = Case::with_owned_outputs(true);
    c.accept_feature();
    let feature_inputs =
        c.f.events(&c.feature)
            .into_iter()
            .rev()
            .find(|event| event["action"] == "check")
            .and_then(|event| event["inputsSha256"].as_str().map(str::to_owned))
            .expect("the accepted feature Work records its tested inputs");
    let preview = c.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let applied = c.apply(&value(&preview));
    assert!(applied.status.success(), "{applied:?}");
    let work = value(&applied)["work"].as_str().unwrap().to_owned();
    let start = c.f.events(&work).remove(0);
    let marker_inputs = start["quarantineVerification"]["verification"]["inputsSha256"]
        .as_str()
        .expect("the marker records the full tested-input identity")
        .to_owned();
    assert_ne!(
        marker_inputs, feature_inputs,
        "the marked plan records the feature Work's state-aware digest, not the full marker digest"
    );
    c.return_frozen(&work);
    c.f.ok(&["work", "check", &work, "--timeout-ms", "2000"], b"");
    let verification_inputs =
        c.f.events(&work)
            .into_iter()
            .rev()
            .find(|event| event["action"] == "check")
            .and_then(|event| event["inputsSha256"].as_str().map(str::to_owned))
            .expect("the verification Work records its tested inputs");
    assert_eq!(
        verification_inputs, marker_inputs,
        "a quarantine verification keeps every guidance path in the frozen full domain"
    );
    let reviewer = c.f.next(&work);
    assert_eq!(reviewer["role"], "reviewer");
    let lead = c.f.give(&work, &reviewer, "approved")["next"].clone();
    c.f.give(&work, &lead, "accepted");
    assert_eq!(c.f.next(&work)["status"], "accepted");
    let goal = c.owner_ok(&[
        "goal",
        "quarantine",
        &c.old,
        "--source-config",
        c.f.root.join("exitbind.json").to_str().unwrap(),
        "--verification-work",
        &work,
        "--request-id",
        REQUEST,
        "--reason",
        REASON,
        "--json",
    ]);
    let recorded = c.apply(&goal);
    assert!(recorded.status.success(), "{recorded:?}");
    assert_eq!(value(&recorded)["residual"], "quarantined_uncredited");
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
}

fn exercise_quarantine_lifecycle(c: Case) {
    c.accept_feature();
    let preview = c.preview(REQUEST);
    assert!(preview.status.success(), "{preview:?}");
    let preview = value(&preview);
    let applied = c.apply(&preview);
    assert!(applied.status.success(), "{applied:?}");
    let response = value(&applied);
    let work = response["work"].as_str().unwrap();
    assert_ne!(work, c.old);
    let start = c.f.events(work).remove(0);
    assert_eq!(start["quarantineVerification"]["protocol"], 1);
    assert_reservation_writer_bounds(&c.f, work, 1);
    assert!(start["quarantineVerification"]
        .get("associationMode")
        .is_none());
    assert!(start.get("governor").is_none());
    assert_eq!(start["quarantineVerification"]["oldCredited"], false);
    assert_eq!(start["quarantineVerification"]["oldReset"], false);
    let other_mode = c.preview_work_only(REQUEST);
    assert!(other_mode.status.success(), "{other_mode:?}");
    let refused = c.apply(&value(&other_mode));
    assert!(!refused.status.success(), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stdout)
            .contains("a different quarantine request already reserved"),
        "fresh Work-only mode must hit the existing admission reservation: {refused:?}"
    );
    let reported =
        c.f.events(&c.old)
            .iter()
            .any(|event| event["action"] == "check_observation_caller_lost");
    if reported {
        assert_eq!(
            start["quarantineVerification"]["predecessor"]["observationOrigin"],
            "configured_lead_reported"
        );
    }
    // Admission advances the owner Goal and therefore the old Work action
    // binding. Refresh navigation; the same request must reuse the same Work.
    assert!(!c.apply(&preview).status.success());
    let refreshed = c.preview(REQUEST);
    assert!(refreshed.status.success(), "{refreshed:?}");
    let repeated = c.apply(&value(&refreshed));
    assert!(repeated.status.success(), "{repeated:?}");
    assert_eq!(value(&repeated)["work"], work);
    let conflicting = c.preview("another-request");
    if conflicting.status.success() {
        assert!(!c.apply(&value(&conflicting)).status.success());
    }
    c.return_frozen(work);
    let inspection = c.f.ok(
        &[
            "run",
            "inspect",
            &format!(".exitbind/runs/work-{}.jsonl", &work[4..]),
            "--json",
        ],
        b"",
    );
    let before = fs::read(c.f.ledger(work)).unwrap();
    let target = inspection["events"].as_array().unwrap().last().unwrap()["eventSha256"]
        .as_str()
        .unwrap();
    assert!(!c
        .f
        .call(
            &[
                "run",
                "record-check",
                &format!(".exitbind/runs/work-{}.jsonl", &work[4..]),
                "--target",
                target,
                "--check-command",
                "exec sh checker.sh",
                "--exit-code",
                "0"
            ],
            b""
        )
        .status
        .success());
    assert_eq!(fs::read(c.f.ledger(work)).unwrap(), before);
    c.f.ok(&["work", "check", work, "--timeout-ms", "2000"], b"");
    let reviewer = c.f.next(work);
    assert_eq!(reviewer["role"], "reviewer");
    let lead = c.f.give(work, &reviewer, "approved")["next"].clone();
    c.f.give(work, &lead, "accepted");
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
    assert_eq!(
        c.f.events(work)
            .iter()
            .filter(|e| e["action"] == "check_observation")
            .count(),
        1
    );
    assert!(!c.f.call(&["work", "check", work], b"").status.success());
    let goal = c.owner_ok(&[
        "goal",
        "quarantine",
        &c.old,
        "--source-config",
        c.f.root.join("exitbind.json").to_str().unwrap(),
        "--verification-work",
        work,
        "--request-id",
        REQUEST,
        "--reason",
        REASON,
        "--json",
    ]);
    let recorded = c.apply(&goal);
    assert!(recorded.status.success(), "{recorded:?}");
    assert_eq!(value(&recorded)["residual"], "quarantined_uncredited");
    let status = c.owner_ok(&["goal", "status", "--json"]);
    assert_eq!(status["journeyMembershipProtocol"], 3);
    assert_eq!(
        status["quarantineResiduals"]["residuals"][0]["old"]["work"],
        c.old
    );
    if reported {
        assert_eq!(
            status["quarantineResiduals"]["residuals"][0]["observationOrigin"],
            "configured_lead_reported"
        );
    }
    assert_eq!(
        status["quarantineResiduals"]["residuals"][0]["oldMember"]["work"],
        c.original_member
    );
    if c.old != c.original_member {
        let members = status["journeyMembers"].as_array().unwrap();
        assert!(members
            .iter()
            .any(|member| member["work"] == c.original_member));
        assert!(!members.iter().any(|member| member["work"] == c.old));
    }
    c.owner_ok(&[
        "goal",
        "incorporate",
        "--goal-id",
        "original-quarantine-goal",
        "--goal",
        "Preserve all original outcomes and unknown evidence",
        "--decision",
        "Continue original outcomes after recording the residual",
        "--none-applicable",
        "findings,blockers,externalActions",
        "--json",
    ]);
    let preserved = c.owner_ok(&["goal", "status", "--json"]);
    assert_eq!(
        preserved["quarantineResiduals"],
        status["quarantineResiduals"]
    );
    assert_eq!(preserved["journeyMembershipProtocol"], 3);
    assert_eq!(fs::read(c.f.ledger(&c.old)).unwrap(), c.old_bytes);
}
