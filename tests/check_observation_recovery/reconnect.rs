use super::sites::configure;
use super::*;

// The fixture owns the direct recorder child so it can observe the same
// admitted process after exit and before reaping it.
pub(super) fn spawn_recorder(f: &Fixture, launch: &Value) -> std::process::Child {
    use std::os::unix::process::CommandExt;
    let argv: Vec<_> = launch["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect();
    assert_eq!(&argv[1..3], &["work", "check-start"]);
    let mut command = support::git_topology::command(argv[0]);
    command
        .current_dir(&f.root)
        .args(["work", "check-record"])
        .args(&argv[3..]);
    f.native_environment(&mut command);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    command.spawn().unwrap()
}

fn wait_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "fixture did not reach the expected state"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn check(f: &Fixture, work: &str, event: Option<&str>, wait_ms: &str) -> Value {
    let mut args = vec![
        "work",
        "check-status",
        work,
        "--duration-ms",
        wait_ms,
        "--json",
    ];
    if let Some(event) = event {
        args.extend(["--event", event]);
    }
    f.ok(&args, b"")
}

#[test]
fn losing_a_waiter_keeps_one_admission_and_two_readers_cannot_start_the_next_check() {
    const PRESERVATION_CHECK: &str = "exec sh checker.sh preserved";
    let f = Fixture::new(
        "printf 'launch\n' >> .exitbind/starts; \
         while [ ! -f .exitbind/release ]; do sleep .03; done; \
         printf 'controlled verification\n'",
    );
    let start = f.ok(
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "recover the first of two checks",
            "--check-command",
            "exec sh checker.sh",
            "--preserve-requirement",
            "identity:keep identity",
            "--preservation-check-command",
            PRESERVATION_CHECK,
            "--review-policy",
            "required",
        ],
        b"",
    );
    let work = start["work"].as_str().unwrap();
    let scoped = f.give(work, &start["next"], "scoped");
    f.give(work, &scoped["next"], "completed");
    let launch = configure(&f, work, "15000", &[PRESERVATION_CHECK]);
    assert_eq!(value(&f.emitted(&launch, b""))["state"], "recorder_started");
    let mut waiter = f
        .command(&[
            "work",
            "check-status",
            work,
            "--duration-ms",
            "8000",
            "--json",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_until(|| f.root.join(".exitbind/starts").exists());
    let in_progress = check(&f, work, None, "0");
    assert_eq!(in_progress["state"], "running");
    let id = in_progress["observationEventSha256"].as_str().unwrap();
    assert_eq!(in_progress["timeoutMs"], 15000);
    assert!(!f.emitted(&launch, b"").status.success());
    waiter.kill().unwrap();
    assert!(!waiter.wait().unwrap().success());

    let reader = || {
        f.command(&[
            "work",
            "check-status",
            work,
            "--event",
            id,
            "--duration-ms",
            "8000",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
    };
    let first = reader();
    let second = reader();
    fs::write(f.root.join(".exitbind/release"), b"continue").unwrap();
    let first = first.wait_with_output().unwrap();
    let second = second.wait_with_output().unwrap();
    assert!(first.status.success() && second.status.success());
    let first = value(&first);
    let second = value(&second);
    assert_eq!(first["state"], "completed", "{first}");
    assert_eq!(first["receipt"]["verified"], true);
    assert_eq!(first["receipt"], second["receipt"]);
    assert_eq!(first["verdict"], json!({"kind":"exit","code":0}));
    assert_eq!(first["timeoutMs"], 15000);

    let ledger = fs::read(f.ledger(work)).unwrap();
    assert_eq!(check(&f, work, Some(id), "0")["receipt"], first["receipt"]);
    assert!(!f.emitted(&launch, b"").status.success());
    assert_eq!(fs::read(f.ledger(work)).unwrap(), ledger);
    let events = f.events(work);
    assert_eq!(
        events
            .iter()
            .filter(|e| e["action"] == "check_observation")
            .count(),
        1
    );
    assert_eq!(events.iter().filter(|e| e["action"] == "check").count(), 1);
    assert_eq!(
        fs::read_to_string(f.root.join(".exitbind/starts")).unwrap(),
        "launch\n"
    );
    let next = super::sites::plan(&f, work, "15000", "lead");
    assert_eq!(next["requirementId"], "identity");
    assert_eq!(next["sites"][0]["state"], "eligible_local");
    assert!(next["sites"][0]["launch"].is_array());
    assert_eq!(fs::read(f.ledger(work)).unwrap(), ledger);

    // Report another result for the same slot through the ordinary Run CLI.
    // Its report is neither a second observed launch nor evidence for A.
    let earlier = events
        .iter()
        .find(|event| event["action"] == "check")
        .unwrap();
    let ledger_path = format!(".exitbind/runs/work-{}.jsonl", &work[4..]);
    let mut report = vec![
        "run",
        "record-check",
        &ledger_path,
        "--target",
        earlier["targetEventSha256"].as_str().unwrap(),
        "--check-command",
        earlier["checkCommand"].as_str().unwrap(),
        "--exit-code",
        "2",
    ];
    if let Some(requirement) = earlier["requirementId"].as_str() {
        report.extend(["--requirement", requirement]);
    }
    f.ok(&report, b"");
    let current = fs::read(f.ledger(work)).unwrap();
    let historical = check(&f, work, Some(id), "0");
    assert_eq!(historical["state"], "stale", "{historical}");
    assert_eq!(historical["verdict"], first["verdict"]);
    assert!(historical.get("receipt").is_none());
    assert_eq!(fs::read(f.ledger(work)).unwrap(), current);
    assert_eq!(
        fs::read_to_string(f.root.join(".exitbind/starts")).unwrap(),
        "launch\n"
    );
}

#[test]
fn a_discarded_reply_keeps_the_exit_one_and_missing_capture_withholds_the_receipt() {
    let f = Fixture::new("printf 'green progress\n'; printf 'real failure\n' >&2; exit 1");
    let work = f.begin();
    let launch = configure(&f, &work, "10000", &[]);
    assert!(f.emitted(&launch, b"").status.success());
    let lost = check(&f, &work, None, "8000");
    assert_eq!(lost["state"], "completed", "{lost}");
    assert_eq!(lost["verdict"], json!({"kind":"exit","code":1}));
    let events = f.events(&work);
    let result = events
        .iter()
        .find(|event| event["action"] == "check")
        .unwrap();
    fs::remove_file(f.root.join(result["stderr"]["path"].as_str().unwrap())).unwrap();
    let second = check(&f, &work, None, "0");
    assert_eq!(second["state"], "missing_proof", "{second}");
    assert!(second.get("receipt").is_none());
    assert_eq!(second["verdict"], lost["verdict"]);
    assert_eq!(f.events(&work), events);
}

#[test]
fn timeout_and_recorder_loss_stay_distinct() {
    let timeout = Fixture::new("printf started > .exitbind/started; exec sleep 20");
    let work = timeout.begin();
    let launch = configure(&timeout, &work, "1500", &[]);
    assert!(timeout.emitted(&launch, b"").status.success());
    let ended = check(&timeout, &work, None, "8000");
    assert_eq!(ended["state"], "timed_out", "{ended}");
    assert_eq!(ended["timeoutMs"], 1500);
    assert!(timeout.root.join(".exitbind/started").exists());
    assert!(ended.get("receipt").is_none());

    let loss = Fixture::new(
        "printf started > .exitbind/started; \
         while [ ! -f .exitbind/release ]; do sleep .03; done; \
         printf finished > .exitbind/finished",
    );
    let work = loss.begin();
    let launch = configure(&loss, &work, "15000", &[]);
    let mut child = spawn_recorder(&loss, &launch);
    wait_until(|| loss.root.join(".exitbind/started").exists());
    let events = loss.events(&work);
    let admission = events
        .iter()
        .find(|event| event["action"] == "check_observation")
        .unwrap();
    let recorder = child.id();
    assert_eq!(admission["observation"]["observer"]["pid"], recorder);
    child.kill().unwrap();
    wait_until(|| {
        fs::read_to_string(format!("/proc/{recorder}/stat"))
            .ok()
            .and_then(|stat| {
                stat.rsplit_once(") ")
                    .map(|(_, fields)| fields.starts_with("Z "))
            })
            == Some(true)
    });
    fs::write(loss.root.join(".exitbind/release"), b"continue").unwrap();
    let lost = check(&loss, &work, None, "0");
    assert!(!child.wait().unwrap().success());
    assert_eq!(lost["state"], "unknown", "{lost}");
    assert!(lost.get("receipt").is_none());
    assert_eq!(loss.events(&work), events);
    assert!(!loss.emitted(&launch, b"").status.success());
}
