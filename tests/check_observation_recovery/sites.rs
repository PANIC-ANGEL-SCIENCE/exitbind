use super::*;
use sha2::{Digest, Sha256};
use std::os::unix::fs::OpenOptionsExt;

pub(super) fn registry(f: &Fixture, value: &Value) {
    let path = f.root.join(".exitbind/check-sites.json");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(&serde_json::to_vec(value).unwrap()).unwrap();
}

pub(super) fn plan(f: &Fixture, work: &str, millis: &str, agent: &str) -> Value {
    f.ok(
        &[
            "work",
            "check-plan",
            work,
            "--agent",
            agent,
            "--timeout-ms",
            millis,
            "--json",
        ],
        b"",
    )
}

pub(super) fn local_site(f: &Fixture, command: &Value) -> Value {
    let host = f.ok(&["work", "check-site-identity", "--json"], b"");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    json!({
        "id":"local-01", "label":"Local recorder", "hostSha256":host["hostSha256"],
        "projectId":null, "callers":["lead"],"checks":[command], "os":host["os"],"arch":host["arch"],
        "runtimes":["standard"], "observation":{
            "health":"ready","validUntilUnixMs":now+120_000,"processUntilUnixMs":now+120_000,
            "storageUntilUnixMs":now+240_000,"memoryMiB":64,"diskMiB":128,
        }
    })
}

pub(super) fn configure(f: &Fixture, work: &str, millis: &str, also_allow: &[&str]) -> Value {
    let empty = plan(f, work, millis, "lead");
    assert_eq!(empty["sites"], json!([]));
    let mut local = local_site(f, &empty["checkCommandSha256"]);
    local["checks"].as_array_mut().unwrap().extend(
        also_allow
            .iter()
            .map(|command| json!(format!("{:x}", Sha256::digest(command.as_bytes())))),
    );
    registry(f, &json!({"version":1,"sites":[local]}));
    let choices = plan(f, work, millis, "lead");
    assert_eq!(choices["sites"][0]["state"], "eligible_local", "{choices}");
    emitted_command(&choices["sites"][0]["launch"])
}

fn emitted_command(command: &Value) -> Value {
    let argv = command.as_array().expect("expected an emitted argv array");
    json!({"argv": argv})
}

#[test]
fn registrations_are_scoped_and_a_selected_site_must_still_be_eligible() {
    let f = Fixture::new("printf started > .exitbind/starts");
    let work = f.begin();
    let initial = plan(&f, &work, "5000", "lead");
    let command = &initial["checkCommandSha256"];
    let local = local_site(&f, command);

    let mut worker = local.clone();
    worker["id"] = json!("worker-temp");
    worker["callers"] = json!(["worker"]);
    worker["hostSha256"] = json!("1".repeat(64));
    worker["expiresUnixMs"] = worker["observation"]["validUntilUnixMs"].clone();

    let mut other_project = local.clone();
    other_project["id"] = json!("other-project");
    other_project["projectId"] = json!("different-project");

    let mut other_check = local.clone();
    other_check["id"] = json!("other-check");
    other_check["checks"] = json!(["2".repeat(64)]);

    let mut expired = worker.clone();
    expired["id"] = json!("expired-01");
    expired["expiresUnixMs"] = json!(1);

    let mut replacement = worker.clone();
    replacement["id"] = json!("worker-replacement");
    replacement["label"] = expired["label"].clone();
    replacement["callers"] = json!(["reviewer"]);

    let mut busy = local.clone();
    busy["id"] = json!("busy-01");
    busy["observation"]["health"] = json!("busy");

    let mut stale = local.clone();
    stale["id"] = json!("stale-01");
    stale["observation"]["validUntilUnixMs"] = json!(1);

    let mut unsuitable = local.clone();
    unsuitable["id"] = json!("unsuitable-01");
    unsuitable["runtimes"] = json!([]);

    let mut inventory = json!({
        "version":1, "sites":[local,worker,other_project,other_check,expired,replacement,
            busy,stale,unsuitable],"checks":{(command.as_str().unwrap()):{"runtime":"standard"}}
    });
    registry(&f, &inventory);
    let view = f.ok(&["work", "check-sites", "--json"], b"");
    assert_eq!(view["sites"].as_array().unwrap().len(), 9);
    assert!(!view.to_string().contains("hostSha256"));
    let view = plan(&f, &work, "5000", "worker");
    assert_eq!(view["sites"].as_array().unwrap().len(), 2);
    assert_eq!(view["sites"][0]["state"], "eligible_handoff");
    assert!(view["sites"][0].get("launch").is_none());
    assert_eq!(view["sites"][1]["state"], "expired");
    let view = plan(&f, &work, "5000", "lead");
    assert_eq!(view["sites"].as_array().unwrap().len(), 4, "{view}");
    assert_eq!(view["sites"][1]["state"], "busy");
    assert_eq!(view["sites"][2]["state"], "stale_health");
    assert_eq!(view["sites"][3]["state"], "incompatible");

    let launch = &view["sites"][0]["launch"];
    let retained = fs::read(f.ledger(&work)).unwrap();
    inventory["sites"][0]["revoked"] = json!(true);
    registry(&f, &inventory);
    let refused = f.emitted(&emitted_command(launch), b"");
    assert!(!refused.status.success());
    let diagnostic = value(&refused);
    assert_eq!(diagnostic["reason"]["code"], "check_selection_mismatch");
    assert_eq!(diagnostic["nextAction"]["readOnly"], true);
    assert!(f
        .emitted(&emitted_command(&diagnostic["nextAction"]["command"]), b"")
        .status
        .success());
    assert_eq!(
        plan(&f, &work, "5000", "lead")["sites"][0]["state"],
        "revoked"
    );
    assert_eq!(fs::read(f.ledger(&work)).unwrap(), retained);
    assert!(!f.root.join(".exitbind/starts").exists());
}

#[test]
fn associated_detached_launch_requires_the_actual_native_owner_session() {
    let mut f = Fixture::new("printf 'launch\\n' >> .exitbind/starts");
    let open_goal = |f: &Fixture, id: &str| {
        let incorporated = f.call(
            &[
                "goal",
                "incorporate",
                "--goal-id",
                id,
                "--goal",
                "Check the local change",
                "--none-applicable",
                "obligations,findings,blockers,decisions,externalActions",
                "--json",
            ],
            b"",
        );
        assert!(incorporated.status.success(), "{incorporated:?}");
    };
    let lead = "check-recorder-native-lead";
    f.native_session = Some(lead.into());
    open_goal(&f, "recorder-owner");
    let work = f.begin();
    let launch = configure(&f, &work, "10000", &[]);
    let before = fs::read(f.ledger(&work)).unwrap();
    let next = f.ok(&["work", "next", &work, "--json"], b"");
    assert_eq!(next["checkPlan"]["readOnly"], true, "{next}");
    let hint = emitted_command(&next["checkPlan"]["command"]);
    assert!(f.emitted(&hint, b"").status.success());

    f.native_session = Some("check-recorder-native-worker".into());
    open_goal(&f, "recorder-worker");
    for foreign in [f.native_session.clone(), None] {
        f.native_session = foreign;
        let default = f.ok(
            &[
                "work",
                "check-plan",
                &work,
                "--timeout-ms",
                "10000",
                "--json",
            ],
            b"",
        );
        let preview = plan(&f, &work, "10000", "lead");
        for projection in [default, preview] {
            assert_eq!(projection["sites"][0]["state"], "eligible_local");
            assert!(projection["sites"][0].get("launch").is_none());
            assert!(projection["localLaunchBlocker"].is_string(), "{projection}");
        }
        assert!(!f.emitted(&launch, b"").status.success());
        let refusal = super::reconnect::spawn_recorder(&f, &launch)
            .wait_with_output()
            .unwrap();
        assert!(!refusal.status.success(), "{refusal:?}");
        assert!(value(&refusal)["error"]
            .as_str()
            .unwrap()
            .contains("verified native Goal owner"));
        assert!(!f.root.join(".exitbind/starts").exists());
        assert_eq!(fs::read(f.ledger(&work)).unwrap(), before);
    }

    f.native_session = Some(lead.into());
    assert!(f.emitted(&launch, b"").status.success());
    // A fresh reader can see the exact receipt without the launch authority.
    f.native_session = None;
    let observed = f.ok(
        &[
            "work",
            "check-status",
            &work,
            "--duration-ms",
            "8000",
            "--json",
        ],
        b"",
    );
    assert_eq!(observed["state"], "completed", "{observed}");
    assert_eq!(observed["receipt"]["verified"], true);
    assert_eq!(
        fs::read_to_string(f.root.join(".exitbind/starts")).unwrap(),
        "launch\n"
    );
    let events = f.events(&work);
    assert_eq!(
        events
            .iter()
            .filter(|e| e["action"] == "check_observation")
            .count(),
        1
    );
    assert_eq!(events.iter().filter(|e| e["action"] == "check").count(), 1);
}

#[test]
fn portable_detached_launch_requires_the_committed_no_admission_proof() {
    let f = Fixture::new("printf started > .exitbind/starts");
    let work = f.begin();
    let launch = configure(&f, &work, "10000", &[]);
    let ledger = f.ledger(&work);
    let before = fs::read(&ledger).unwrap();
    let proof = ledger.with_extension("no-native-admission.json");
    let marker = ledger.with_extension("no-native-admission.commit");
    assert!(proof.is_file());
    assert_eq!(fs::metadata(&marker).unwrap().len(), 0);
    fs::remove_file(marker).unwrap();

    let site_plan = plan(&f, &work, "10000", "lead");
    assert_eq!(site_plan["sites"][0]["state"], "eligible_local");
    assert!(site_plan["sites"][0].get("launch").is_none());
    assert!(!f.emitted(&launch, b"").status.success());
    assert!(proof.is_file());
    assert!(!f.root.join(".exitbind/starts").exists());
    assert_eq!(fs::read(ledger).unwrap(), before);
}
