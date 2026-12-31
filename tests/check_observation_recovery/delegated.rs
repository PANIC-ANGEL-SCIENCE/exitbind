use super::*;

const COMMAND: &str = "exec sh checker.sh";
const GOAL: &str = "Use verified integration evidence on the original Work.";
const CSV: &str = "name,count\na,1\n";

fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn check_requirements() -> Value {
    json!({"runtime":"standard","expectedMs":100,"memoryMiB":16,"diskMiB":32,"resultRetentionMs":1000})
}

fn requirements_digest() -> String {
    digest(&serde_json::to_vec(&check_requirements()).unwrap())
}

fn make_key(path: &std::path::Path) -> String {
    let output = support::git_topology::command("/usr/bin/ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    fs::read_to_string(path.with_extension("pub"))
        .unwrap()
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
}

fn sign_in(path: &std::path::Path, payload: &str, namespace: &str) -> String {
    let mut process = support::git_topology::command("/usr/bin/ssh-keygen")
        .args(["-Y", "sign", "-n", namespace, "-f"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    process
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let output = process.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn named(f: &Fixture) -> String {
    fs::write(f.root.join("goal.md"), GOAL).unwrap();
    f.ok(
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "delegate-fixture",
            "--goal",
            GOAL,
            "--none-applicable",
            "findings,blockers,decisions,externalActions",
            "--json",
        ],
        b"",
    );
    f.ok(
        &[
            "goal",
            "require",
            "--goal-id",
            "delegate-fixture",
            "--requirement",
            "integration",
            "--obligation",
            GOAL,
            "--artifact",
            "goal.md",
            "--json",
        ],
        b"",
    );
    f.ok(
        &["goal", "cover", "--goal-id", "delegate-fixture", "--json"],
        b"",
    );
    let start = f.ok(
        &[
            "work",
            "begin",
            "change",
            "--goal",
            GOAL,
            "--goal-id",
            "delegate-fixture",
            "--requirement",
            "integration",
            "--artifact",
            "checker.sh",
            "--check-command",
            COMMAND,
            "--review-policy",
            "required",
            "--scope",
            "integration",
        ],
        b"",
    );
    let work = start["work"].as_str().unwrap().to_owned();
    let worker = f.give(&work, &start["next"], "scoped")["next"].clone();
    f.give(&work, &worker, "completed");
    work
}

fn site(id: &str, host: &str, binary: &str, config: &str, key: &str) -> Value {
    let at = now();
    json!({
        "id":id,"label":id,"hostSha256":host,"projectId":null,"callers":["lead"],
        "checks":[digest(COMMAND.as_bytes())],"os":"linux","arch":std::env::consts::ARCH,
        "runtimes":["standard"],"observation":{"health":"ready","validUntilUnixMs":at+120_000,
            "processUntilUnixMs":at+120_000,"storageUntilUnixMs":at+240_000,
            "memoryMiB":64,"diskMiB":128},
        "delegation":{"publicKey":key,"executableSha256":binary,"configSha256":config}
    })
}

fn signed_receipt(payload: &str, key: &std::path::Path) -> Value {
    let request: Value = serde_json::from_str(payload).unwrap();
    let host = &request["observer"]["hostSha256"];
    let moment = now();
    // This fixture supplies a signed observer result to exercise import.
    // Real second-host recording is a separate installed field case.
    let receipt = format!(
        "{{\"protocol\":1,\"requestSha256\":{},\"hostSha256\":{host},\"context\":{},\"producer\":{},\"startedUnixMs\":{moment},\"finishedUnixMs\":{moment},\"durationMs\":0,\"verdict\":{{\"state\":\"completed\",\"process\":{{\"kind\":\"exit\",\"code\":0}},\"stdout\":{{\"sha256\":{},\"bytes\":1}},\"stderr\":{{\"sha256\":{},\"bytes\":0}}}}}}",
        json!(digest(payload.as_bytes())),
        json!({"version":1,"state":"available","hostSha256":host,
            "bootSha256":"2".repeat(64),"pidNamespaceSha256":"3".repeat(64)}),
        json!({"name":"exitbind","version":env!("CARGO_PKG_VERSION"),"os":"linux",
            "executableSha256":request["observer"]["executableSha256"]}),
        json!(digest(b"a")), json!(digest(b"")),
    );
    json!({"signature":sign_in(key,&receipt,"exitbind-check-receipt-v1"),"payload":receipt,"stdout":"61","stderr":""})
}

#[test]
fn signed_remote_receipt_is_one_effect_and_remains_subject_to_review() {
    let mut f = Fixture::new("printf launch > .exitbind/must-not-run");
    f.native_session = Some("delegate-fixture-native-owner".into());
    let csv = f.root.join("events.csv");
    fs::write(&csv, CSV).unwrap();
    let work = named(&f);
    let keys = support::temp_in(None, "remote-fixture-keys");
    let origin_key = keys.join("origin");
    let observer_key = keys.join("observer");
    let origin_public = make_key(&origin_key);
    let observer_public = make_key(&observer_key);
    let host = f.ok(&["work", "check-site-identity", "--json"], b"");
    let binary = digest(&fs::read(env!("CARGO_BIN_EXE_exitbind")).unwrap());
    let config = digest(&fs::read(f.root.join("exitbind.json")).unwrap());
    let origin = site(
        "origin",
        host["hostSha256"].as_str().unwrap(),
        &binary,
        &config,
        &origin_public,
    );
    let observer_binary = "e".repeat(64);
    let observer = site(
        "observer",
        &"1".repeat(64),
        &observer_binary,
        &config,
        &observer_public,
    );
    let command = digest(COMMAND.as_bytes());
    let mut registry =
        json!({"version":1,"sites":[origin,observer],"checks":{(&command):check_requirements()}});
    super::sites::registry(&f, &registry);
    let delegate = [
        "work",
        "check-delegate",
        &work,
        "origin",
        "observer",
        "--timeout-ms",
        "15000",
        "--json",
    ];
    let first = f.ok(&delegate, b"");
    assert_eq!(f.ok(&delegate, b"")["payload"], first["payload"]);
    let pending = fs::read(f.ledger(&work)).unwrap();
    assert!(!f
        .call(&["work", "check", &work, "--json"], b"")
        .status
        .success());
    assert_eq!(fs::read(f.ledger(&work)).unwrap(), pending);
    let payload = first["payload"].as_str().unwrap();
    let admission: Value = serde_json::from_str(payload).unwrap();
    assert_eq!(admission["requirementsSha256"], requirements_digest());
    let transfer = signed_receipt(payload, &observer_key);
    let bytes = serde_json::to_vec(&transfer).unwrap();
    let mut tampered = transfer.clone();
    tampered["stdout"] = json!("62");
    let import = ["work", "check-import", &work, "--json"];
    assert!(!f
        .call(&import, &serde_json::to_vec(&tampered).unwrap())
        .status
        .success());
    registry["sites"][1]["revoked"] = json!(true);
    super::sites::registry(&f, &registry);
    assert!(!f.call(&import, &bytes).status.success());
    assert_eq!(fs::read(f.ledger(&work)).unwrap(), pending);
    registry["sites"][1]["revoked"] = json!(false);
    registry["checks"][&command]["diskMiB"] = json!(64);
    super::sites::registry(&f, &registry);
    let changed = f.call(&import, &bytes);
    assert!(!changed.status.success());
    assert_eq!(
        value(&changed)["reason"]["code"],
        "delegation_requirements_mismatch"
    );
    assert_eq!(fs::read(f.ledger(&work)).unwrap(), pending);
    registry["checks"][&command] = check_requirements();
    registry["checks"][&"3".repeat(64)] = json!({"runtime":"unrelated"});
    super::sites::registry(&f, &registry);

    assert_eq!(f.ok(&import, &bytes)["state"], "committed");
    let ledger = fs::read(f.ledger(&work)).unwrap();
    registry["checks"][&command]["diskMiB"] = json!(64);
    super::sites::registry(&f, &registry);
    assert_eq!(f.ok(&import, &bytes)["state"], "already_committed");
    registry["checks"][&command] = check_requirements();
    super::sites::registry(&f, &registry);
    assert_eq!(fs::read(f.ledger(&work)).unwrap(), ledger);
    let status = f.ok(&["work", "check-status", &work, "--json"], b"");
    assert_eq!(status["state"], "completed");
    assert_eq!(status["origin"], "delegated");
    assert_eq!(status["receipt"]["verified"], true);
    assert!(!f.root.join(".exitbind/must-not-run").exists());
    let events = f.events(&work);
    assert_eq!(
        events
            .iter()
            .filter(|event| event["action"] == "check")
            .count(),
        1
    );
    assert!(!events.iter().any(|event| event["outcome"] == "accepted"));
    let check = events
        .iter()
        .find(|event| event["action"] == "check")
        .unwrap();
    let review = f.ok(&["work", "detail", &work, "--json"], b"");
    assert_eq!(review["recipient"]["role"], "reviewer");
    let item = review["sections"]["evidence"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["eventSha256"] == check["eventSha256"])
        .unwrap();
    let remote = &item["remoteObservation"];
    assert_eq!(remote["origin"], "delegated");
    assert_eq!(remote["verified"], true);
    assert_eq!(remote["admissionSha256"], first["eventSha256"]);
    assert_eq!(remote["recorderExecutableSha256"], observer_binary);
    assert_eq!(remote["writerProducer"], check["producer"]);
    assert_eq!(
        remote["receiptSha256"],
        digest(&serde_json::to_vec(&check["remoteReceipt"]).unwrap())
    );

    let reviewer = f.next(&work);
    assert_eq!(reviewer["role"], "reviewer");
    let lead = f.give(&work, &reviewer, "approved")["next"].clone();
    f.give(&work, &lead, "accepted");
    f.ok(
        &[
            "goal",
            "close",
            "--goal-id",
            "delegate-fixture",
            "--result-ref",
            &work,
            "--json",
        ],
        b"",
    );
    let finish = f.ok(&["goal", "status", "--json"], b"");
    assert_eq!(finish["closure"]["closed"], true);
    assert_eq!(finish["requirements"]["coverageCurrent"], true);

    fs::write(&csv, "name,count\na,2\n").unwrap();
    let stale = f.ok(&["work", "check-status", &work, "--json"], b"");
    assert_eq!(stale["state"], "stale");
    assert!(stale.get("receipt").is_none());
    assert_eq!(stale["checkEventSha256"], check["eventSha256"]);
    let historical = f.ok(&["goal", "status", "--json"], b"");
    assert_eq!(historical["closure"], finish["closure"]);
    assert_eq!(historical["requirements"]["coverageCurrent"], false);
    fs::write(&csv, CSV).unwrap();
    let restored = f.ok(&["work", "check-status", &work, "--json"], b"");
    assert_eq!(restored["state"], "completed");
    assert_eq!(restored["receipt"], status["receipt"]);
    assert!(!f.root.join(".exitbind/must-not-run").exists());

    let local = Fixture::new("printf 'local result'");
    let work = local.begin();
    local.ok(&["work", "check", &work, "--json"], b"");
    let review = local.ok(&["work", "detail", &work, "--json"], b"");
    assert_eq!(review["recipient"]["role"], "reviewer");
    let items = review["sections"]["evidence"]["items"].as_array().unwrap();
    assert!(items.iter().any(|item| item["kind"] == "check"));
    assert!(items
        .iter()
        .all(|item| item.get("remoteObservation").is_none()));
}

#[test]
fn authenticated_recorder_rejects_stale_inputs_and_launches_once_after_replay() {
    let temporary = support::temp_in(None, "delegated-recorder");
    let product = temporary.join("product");
    let control = temporary.join("control");
    let store = temporary.join("state");
    let bindings = temporary.join("bindings");
    for path in [&product, &control, &store] {
        fs::create_dir(path).unwrap();
    }
    support::git_topology::repository(&product);
    let script = b"printf 'launch\\n' >> ../count\nprintf 'green progress\\n'\nexit 1\n";
    fs::write(product.join("checker.sh"), script).unwrap();
    let binary_path = env!("CARGO_BIN_EXE_exitbind");
    let setup = support::git_topology::command(binary_path)
        .env("EXITBIND_BINDINGS_DIR", &bindings)
        .args([
            "init",
            "--mode",
            "local",
            "--project-id",
            "remote-fixture",
            "--root",
        ])
        .arg(&product)
        .arg("--control-root")
        .arg(&control)
        .arg("--state-root")
        .arg(&store)
        .arg("--skip-skills")
        .output()
        .unwrap();
    assert!(setup.status.success(), "{setup:?}");
    let cfg = control.join("exitbind.json");
    let call = |argv: &[&str], stdin: &[u8]| {
        let mut child = support::git_topology::command(binary_path)
            .env("EXITBIND_BINDINGS_DIR", &bindings)
            .current_dir(&product)
            .args(argv)
            .arg("--config")
            .arg(&cfg)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        child.wait_with_output().unwrap()
    };
    let host = value(&call(&["work", "check-site-identity", "--json"], b""));
    let binary = digest(&fs::read(binary_path).unwrap());
    let config = digest(&fs::read(&cfg).unwrap());
    let origin_key = temporary.join("origin");
    let observer_key = temporary.join("observer");
    let origin_public = make_key(&origin_key);
    let observer_public = make_key(&observer_key);
    let at = now();
    let origin_host = "1".repeat(64);
    let observer_host = host["hostSha256"].as_str().unwrap();
    let mut origin = site("origin", &origin_host, &binary, &config, &origin_public);
    let mut observer = site(
        "observer",
        observer_host,
        &binary,
        &config,
        &observer_public,
    );
    for entry in [&mut origin, &mut observer] {
        entry["projectId"] = json!("remote-fixture");
    }
    let registry_dir = store.join(".exitbind");
    fs::create_dir_all(&registry_dir).unwrap();
    use std::os::unix::fs::OpenOptionsExt;
    let mut registry = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(registry_dir.join("check-sites.json"))
        .unwrap();
    let registry_path = registry_dir.join("check-sites.json");
    let mut sites = json!({"version":1,"sites":[origin,observer]});
    registry
        .write_all(&serde_json::to_vec(&sites).unwrap())
        .unwrap();
    drop(registry);
    let snapshot = |source: &[u8]| {
        digest(
            &serde_json::to_vec(&json!({
                "coverage":"product-root-files-v1",
                "entries":[["checker.sh","file",digest(source)]]
            }))
            .unwrap(),
        )
    };
    let endpoint = |site: &str, host: &str, key: &str| {
        format!(
        "{{\"site\":{},\"hostSha256\":{},\"executableSha256\":{},\"configSha256\":{},\"publicKey\":{}}}",
        json!(site),json!(host),json!(binary),json!(config),json!(key))
    };
    let placeholder = json!("4".repeat(64));
    let requirements = requirements_digest();
    let make_request = |inputs: &str,
                        source: &[u8],
                        work: &str,
                        attempt: u64,
                        time: (u64, u64, u64)| {
        format!(
        concat!(
            "{{\"protocol\":1,\"origin\":{},\"observer\":{},\"project\":\"remote-fixture\",\"caller\":\"lead\",",
            "\"work\":{},\"runId\":{d},\"attempt\":{attempt},\"head\":{d},\"target\":{d},\"subject\":{d},\"inputs\":{},",
            "\"goal\":{{\"goalId\":\"synthetic-goal\",\"revision\":1,\"eventSha256\":{d},\"requirements\":[",
            "{{\"id\":\"integration\",\"revision\":1,\"textSha256\":{d},\"sourceSha256\":{d}}}]}},",
            "\"checker\":{{\"path\":\"checker.sh\",\"sha256\":{}}},\"command\":{},\"commandSha256\":{},\"policySha256\":{d},\"requirementsSha256\":{},",
            "\"admittedUnixMs\":{},\"timeoutMs\":{},\"deadlineUnixMs\":{},\"expiresUnixMs\":{}}}"
        ),
        endpoint("origin",&origin_host,&origin_public),
        endpoint("observer",observer_host,&observer_public),
        json!(format!("smw_{}", work.repeat(64))),
        json!(inputs),json!(digest(source)),json!(COMMAND),json!(digest(COMMAND.as_bytes())),json!(requirements),
        time.0,time.1,time.0+time.1,time.2,
        d=placeholder,attempt=attempt,
    )
    };
    let send = |request: &str, key: &std::path::Path| {
        let signature = sign_in(key, request, "exitbind-check-admission-v1");
        let wire = serde_json::to_vec(&json!({"payload":request,"signature":signature})).unwrap();
        call(&["work", "check-execute", "--json"], &wire)
    };
    let time = (at, 15_000, at + 60_000);
    let matching = snapshot(script);
    let request = make_request(&matching, script, "5", 1, time);
    let stale = make_request(&"f".repeat(64), script, "5", 1, time);
    let expired = make_request(&matching, script, "5", 1, (at - 1000, 1, at - 1));
    let missing = send(&request, &origin_key);
    assert!(!missing.status.success());
    assert_eq!(
        value(&missing)["reason"]["code"],
        "delegation_requirements_mismatch"
    );
    assert!(!registry_dir.join("delegation").exists());
    assert!(!temporary.join("count").exists());
    sites["checks"] = json!({(digest(COMMAND.as_bytes())):check_requirements()});
    fs::write(&registry_path, serde_json::to_vec(&sites).unwrap()).unwrap();
    let without_requirements = request.replacen(
        &format!(",\"requirementsSha256\":{}", json!(requirements)),
        "",
        1,
    );
    assert!(!send(&without_requirements, &origin_key).status.success());
    assert!(!send(&request, &observer_key).status.success());
    assert!(!send(&stale, &origin_key).status.success());
    assert!(!send(&expired, &origin_key).status.success());
    sites["sites"][0]["revoked"] = json!(true);
    fs::write(&registry_path, serde_json::to_vec(&sites).unwrap()).unwrap();
    assert!(!send(&request, &origin_key).status.success());
    assert!(!temporary.join("count").exists());
    sites["sites"][0]["revoked"] = json!(false);
    fs::write(&registry_path, serde_json::to_vec(&sites).unwrap()).unwrap();

    let process = send(&request, &origin_key);
    assert!(process.status.success(), "{process:?}");
    let receipt = value(&process);
    let payload: Value = serde_json::from_str(receipt["payload"].as_str().unwrap()).unwrap();
    assert_eq!(
        payload["verdict"]["process"],
        json!({"kind":"exit","code":1})
    );
    assert_eq!(receipt, value(&send(&request, &origin_key)));
    let different_attempt = make_request(&matching, script, "5", 2, time);
    assert!(!send(&different_attempt, &origin_key).status.success());
    assert_eq!(
        fs::read_to_string(temporary.join("count")).unwrap(),
        "launch\n"
    );

    let slow = b"printf 'timeout-start\n' >> ../count\nexec sleep 30\n";
    fs::write(product.join("checker.sh"), slow).unwrap();
    let at = now();
    let timeout = make_request(&snapshot(slow), slow, "6", 1, (at, 2500, at + 60_000));
    let timed = send(&timeout, &origin_key);
    assert!(timed.status.success(), "{timed:?}");
    let timed = value(&timed);
    let timed_payload: Value = serde_json::from_str(timed["payload"].as_str().unwrap()).unwrap();
    assert_eq!(timed_payload["verdict"]["state"], "timeout");
    assert_eq!(timed, value(&send(&timeout, &origin_key)));
    assert_eq!(
        fs::read_to_string(temporary.join("count")).unwrap(),
        "launch\ntimeout-start\n"
    );
}
