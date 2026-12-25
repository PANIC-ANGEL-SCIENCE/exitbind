//! A committed permit returns current forms; old forms cannot mutate state.
mod support;

use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Output, Stdio},
};

fn run(root: &Path, args: &[String], input: Option<&str>) -> Output {
    let mut command = support::git_topology::command(env!("CARGO_BIN_EXE_exitbind"));
    support::git_topology::isolate(&mut command);
    command
        .current_dir(root)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().unwrap();
    if let Some(input) = input {
        // A command may refuse and exit before reading stdin; its output is still asserted.
        if let Err(error) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
        }
    }
    child.wait_with_output().unwrap()
}

fn value(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn invoke(root: &Path, args: &[&str]) -> Value {
    value(run(
        root,
        &args.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        None,
    ))
}

fn assert_complete_route_flags(route: &Value, response: &Value) {
    for field in ["sameConfigRequired", "sameExecutableRequired"] {
        assert_eq!(
            route
                .get(field)
                .or_else(|| response["routeDefaults"].get(field))
                .and_then(Value::as_bool),
            Some(false),
            "{field}: {response}"
        );
    }
}

fn form(root: &Path, work: &str, value: &Value, label: &str) -> Vec<String> {
    let forms = value
        .get("actionForms")
        .unwrap_or(&value["effectiveAction"]);
    let choice = forms["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| {
            c["label"] == label
                || (c["kind"] == "outcome_template"
                    && c["outcomes"]
                        .as_array()
                        .is_some_and(|outcomes| outcomes.iter().any(|item| item == label)))
        })
        .unwrap();
    let mut command = choice["command"].clone();
    for argument in command["argv"].as_array_mut().unwrap() {
        if argument == "<REASON>" {
            *argument = Value::String("A literal fixture reason; no shell interpolation".into());
        } else if argument == "<OUTCOME>" {
            *argument = Value::String(label.into());
        }
    }
    assert_complete_route_flags(&command, value);
    let argv = command["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(argv[0], env!("CARGO_BIN_EXE_exitbind"));
    assert_eq!(argv[argv.len() - 2], "--config");
    assert_eq!(
        argv[argv.len() - 1],
        root.join("exitbind.json").to_str().unwrap()
    );
    assert_eq!(argv[1], "work");
    assert_eq!(argv[2], "return");
    assert_eq!(argv[3], work);
    argv.into_iter().skip(1).collect()
}

fn handoff(value: &Value) -> Vec<String> {
    let route = &value["recipientHandoff"];
    assert_eq!(route["state"], "conditional_read", "{value}");
    let command = &route["command"];
    assert_complete_route_flags(command, value);
    let args = command["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(args[0], env!("CARGO_BIN_EXE_exitbind"));
    assert_eq!(&args[1..3], &["work", "detail"]);
    assert!(args.iter().any(|arg| arg == "--context"));
    args[1..].to_vec()
}

#[test]
fn post_permit_forms_are_current_and_old_return_binding_refuses() {
    let root = support::temp("post-permit actions with spaces");
    support::git_topology::repository(&root);
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("README.md"), "Current action fixture\n").unwrap();
    let setup = invoke(
        &root,
        &[
            "setup",
            "--mode",
            "portable",
            "--root",
            ".",
            "--worker-observe",
            "README.md,src",
            "--worker-write",
            "src",
            "--worker-commands",
            "test -s src/result.txt",
            "--reviewer-observe",
            "README.md,src",
            "--reviewer-write",
            "none",
            "--reviewer-commands",
            "none",
            "--goal",
            "Produce the result file",
            "--check-command",
            "test -s src/result.txt",
            "--review-policy",
            "required",
            "--json",
            "--apply",
        ],
    );
    let args = setup["next"]["argv"][0]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|a| a.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let started = value(run(&root, &args, None));
    let work = started["work"].as_str().unwrap();
    let scoped = value(run(
        &root,
        &form(&root, work, &started, "scoped"),
        Some("Bound result-file scope"),
    ));
    assert_eq!(scoped["routeDefaults"]["sameConfigRequired"], false);
    assert_eq!(scoped["routeDefaults"]["sameExecutableRequired"], false);
    assert!(scoped["effectiveAction"]["beforeEditing"]["command"]
        .get("sameConfigRequired")
        .is_none());
    let worker = scoped["currentDelivery"].clone();
    assert_eq!(worker["kind"], "work_actor_context");
    assert_eq!(worker["requiredContentComplete"], true);
    assert_eq!(worker["instructions"]["profile"]["complete"], true);
    let offered_handoff = handoff(&scoped);
    let received = value(run(&root, &offered_handoff, None));
    assert_eq!(
        received["recipientHandoff"]["state"],
        "verified_current_session"
    );
    assert_eq!(
        received["recipient"]["assignment"],
        worker["recipient"]["assignment"]
    );
    assert_eq!(
        form(&root, work, &received, "completed"),
        form(&root, work, &scoped, "completed")
    );
    let old_return = form(&root, work, &scoped, "completed");
    let mut permit_command = scoped["effectiveAction"]["beforeEditing"]["command"].clone();
    for argument in permit_command["argv"].as_array_mut().unwrap() {
        if argument == "<OPERATION>" {
            *argument = Value::String("Write result file".into());
        }
    }
    assert_complete_route_flags(&permit_command, &scoped);
    let permit_argv = permit_command["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(permit_argv[0], env!("CARGO_BIN_EXE_exitbind"));
    assert_eq!(permit_argv[1], "work");
    assert_eq!(permit_argv[2], "permit");
    assert_eq!(permit_argv[3], work);
    let permit_args = permit_argv.into_iter().skip(1).collect::<Vec<_>>();
    let permit_output = run(&root, &permit_args, None);
    assert!(permit_output.stdout.len() <= 256 * 1024);
    let permit = value(permit_output);
    assert_eq!(permit["allowed"], true);
    let continuity = &permit["currentDelivery"];
    assert_eq!(continuity["kind"], "work_context_continuity");
    assert_eq!(continuity["complete"], false);
    assert_eq!(continuity["baseBinding"], worker["binding"]);
    assert_eq!(continuity["contextIdentity"], worker["contextIdentity"]);
    assert!(permit["currentGrant"].is_object());
    // This read is a regression oracle, not part of the actor's action flow.
    // The compact content identities must match the actual current detail.
    let direct = invoke(&root, &["work", "detail", work, "--json"]);
    assert_eq!(continuity["binding"], direct["binding"]);
    assert_eq!(continuity["contextIdentity"], direct["contextIdentity"]);
    assert_eq!(
        worker["instructions"]["profile"]["content"],
        direct["recipientContext"]["profile"]["content"]
    );
    let loop_state = &direct["sections"]["assignment"]["assignment"]["context"]["loop"];
    for field in ["state", "budget", "spent", "noInformationStreak"] {
        assert_eq!(continuity["governor"][field], loop_state[field]);
    }
    assert!(!permit["effectiveAction"]["choices"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(permit["effectiveAction"]["exists"], true);
    assert_ne!(permit["effectiveAction"]["binding"], worker["binding"]);
    assert_eq!(permit["effect"], "recorded");
    assert!(permit["nextAction"]["when"]
        .as_str()
        .unwrap()
        .contains("current return form already delivered"));
    let stale_handoff = run(&root, &offered_handoff, None);
    assert!(!stale_handoff.status.success());
    assert!(!String::from_utf8_lossy(&stale_handoff.stdout).contains("recipientContext"));
    fs::write(root.join("src/result.txt"), "The requested result\n").unwrap();
    let stale = run(
        &root,
        &old_return,
        Some("Stale form must not return this result"),
    );
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("binding is stale"));
    let next_step = invoke(&root, &["work", "next", work, "--json"]);
    assert_eq!(
        next_step["currentDelivery"]["kind"],
        "work_context_reference"
    );
    assert_eq!(
        next_step["currentDelivery"]["contextIdentity"],
        worker["contextIdentity"]
    );
    assert_ne!(
        next_step["currentDelivery"]["inputsSha256"],
        continuity["inputsSha256"]
    );
    let next_return = form(&root, work, &permit, "completed");
    assert_eq!(next_return, form(&root, work, &next_step, "completed"));
    let next = &permit["nextAction"];
    assert_complete_route_flags(next, &permit);
    let next_argv = next["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(!next_argv.iter().any(|arg| arg == "--view"));
    let changed_detail = value(run(&root, &next_argv[1..], None));
    assert_eq!(changed_detail["complete"], true);
    assert_eq!(
        next_step["currentDelivery"]["contextIdentity"],
        changed_detail["contextIdentity"]
    );
    assert_eq!(
        next_step["currentDelivery"]["inputsSha256"],
        changed_detail["sections"]["assignment"]["residual"]["snapshot"]["inputsSha256"]
    );
    assert_eq!(next_return, form(&root, work, &changed_detail, "completed"));
    let returned_output = run(&root, &next_return, Some("Produced src/result.txt"));
    assert!(returned_output.stdout.len() <= 256 * 1024);
    let returned = value(returned_output);
    assert_eq!(returned["effect"], "recorded");
    assert!(returned.get("currentDelivery").is_none());
    assert_eq!(returned["effectiveAction"]["kind"], "check");
    assert!(returned["effectiveAction"]
        .get("mechanicalAction")
        .is_none());
    assert_eq!(
        returned["effectiveAction"]["executionOptions"]["timeoutMs"]["minimum"],
        1
    );
    assert!(returned["effectiveAction"]["meaning"]
        .as_str()
        .unwrap()
        .contains("current frozen"));
    let check = &returned["effectiveAction"]["command"];
    assert_complete_route_flags(check, &returned);
    let argv = check["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(argv[0], env!("CARGO_BIN_EXE_exitbind"));
    let checked = value(run(&root, &argv[1..], None));
    assert_eq!(checked["result"]["code"], 0);
    assert_eq!(checked["currentDelivery"]["requiredContentComplete"], true);
    assert_eq!(checked["effectiveAction"]["kind"], "spawn");
    assert!(!checked["eventSha256"].is_null());
    let reviewer_handoff = handoff(&checked);
    let reviewer = value(run(&root, &reviewer_handoff, None));
    assert_eq!(reviewer["recipient"]["role"], "reviewer");
    assert_eq!(
        reviewer["recipientHandoff"]["state"],
        "verified_current_session"
    );
    assert!(!run(&root, &offered_handoff, None).status.success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn changed_worker_instructions_require_current_full_context() {
    let root = support::temp("changed recipient instructions");
    support::git_topology::repository(&root);
    fs::write(root.join("README.md"), "Current instruction fixture\n").unwrap();
    let setup = invoke(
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
            "README.md",
            "--worker-commands",
            "true",
            "--goal",
            "Exercise changed recipient instructions",
            "--check-command",
            "true",
            "--review-policy",
            "omitted",
            "--json",
            "--apply",
        ],
    );
    let begin_args = setup["next"]["argv"][0]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|word| word.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let started = value(run(&root, &begin_args, None));
    let work = started["work"].as_str().unwrap();
    let scoped = value(run(
        &root,
        &form(&root, work, &started, "scoped"),
        Some("scope"),
    ));
    let worker = &scoped["currentDelivery"];
    assert_eq!(worker["requiredContentComplete"], true);
    let old_recipient = worker["contextIdentity"]["recipientSha256"].clone();
    let old_handoff = handoff(&scoped);
    let config: Value =
        serde_json::from_slice(&fs::read(root.join("exitbind.json")).unwrap()).unwrap();
    let profile = root.join(config["agents"]["worker"]["profile"].as_str().unwrap());
    let mut content = fs::read_to_string(&profile).unwrap();
    content.push_str("\nChanged worker instruction from the fixture owner.\n");
    fs::write(&profile, &content).unwrap();
    let refused = run(&root, &old_handoff, None);
    assert!(!refused.status.success());
    assert!(!String::from_utf8_lossy(&refused.stdout).contains(&content));
    let mut permit = scoped["effectiveAction"]["beforeEditing"]["command"]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    for word in &mut permit {
        if word == "<OPERATION>" {
            *word = "Apply the current instruction".into();
        }
    }
    let output = run(&root, &permit[1..], None);
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("changed") || error.contains("stale"),
            "{output:?}"
        );
        let current = invoke(&root, &["work", "detail", work, "--json"]);
        assert_eq!(current["recipientContext"]["profile"]["content"], content);
    } else {
        let response = value(output);
        let delivery = &response["currentDelivery"];
        if delivery["kind"] == "work_context_continuity" {
            assert_ne!(
                delivery["contextIdentity"]["recipientSha256"],
                old_recipient
            );
        } else {
            assert_eq!(delivery["kind"], "work_actor_context");
            assert_eq!(delivery["instructions"]["profile"]["content"], content);
        }
        let command = response["full"]["command"]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| word.as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(command[0], env!("CARGO_BIN_EXE_exitbind"));
        let current = value(run(&root, &command[1..], None));
        assert_eq!(current["recipientContext"]["profile"]["content"], content);
        assert_ne!(current["contextIdentity"]["recipientSha256"], old_recipient);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unreadable_required_scope_withholds_dependent_forms_but_keeps_block_report() {
    let root = support::temp("unreadable required scope");
    support::git_topology::repository(&root);
    fs::write(root.join("README.md"), "Fixture\n").unwrap();
    let setup = invoke(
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
            "README.md",
            "--worker-commands",
            "true",
            "--goal",
            "Retain the full scope",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--json",
            "--apply",
        ],
    );
    let begin = setup["next"]["argv"][0]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|a| a.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let started = value(run(&root, &begin, None));
    let work = started["work"].as_str().unwrap();
    let scoped = value(run(
        &root,
        &form(&root, work, &started, "scoped"),
        Some(&"x".repeat(200_068)),
    ));
    let detail = invoke(&root, &["work", "detail", work, "--json"]);
    for response in [&scoped, &detail] {
        assert_eq!(
            response["recipientHandoff"]["state"], "required_context_missing",
            "{response}"
        );
        assert!(response["recipientHandoff"]["missing"]
            .as_str()
            .unwrap()
            .contains("evidence"));
        assert_eq!(response["effectiveAction"]["exists"], false);
        assert_eq!(response["effectiveAction"]["requiresDetail"], true);
        assert!(response["effectiveAction"]["delegation"].is_null());
        let forms = response
            .get("actionForms")
            .unwrap_or(&response["effectiveAction"]);
        assert!(forms["beforeEditing"].is_null());
        assert!(forms["currentGrant"].is_null());
        assert!(forms["choices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|choice| choice["label"] == "blocked"));
    }
    for navigation in [
        invoke(
            &root,
            &["work", "detail", work, "--view", "action", "--json"],
        ),
        invoke(&root, &["work", "next", work, "--json"]),
        invoke(&root, &["work", "next", work, "--full", "--json"]),
    ] {
        assert_eq!(
            navigation["recipientHandoff"]["state"], "required_context_missing",
            "{navigation}"
        );
        assert_eq!(navigation["effectiveAction"]["exists"], false);
        assert_eq!(navigation["effectiveAction"]["requiresDetail"], true);
        assert!(navigation["effectiveAction"]["beforeEditing"].is_null());
        assert!(navigation["effectiveAction"]["delegation"].is_null());
        assert!(navigation["next"]["current"]["actionForm"]["beforeEditing"].is_null());
    }
    let read = detail["sections"]["evidence"]["items"][0]["artifact"]["access"]["legacySection"]
        ["command"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|v| v.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(!run(&root, &read, None).status.success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recoverable_grouped_overflow_keeps_current_forms_conditional_on_section_reads() {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let base = support::temp("paged required scope");
    let root = base
        .join("long-control-location-a".repeat(5))
        .join("long-control-location-b".repeat(5))
        .join("long-control-location-c".repeat(5));
    fs::create_dir_all(&root).unwrap();
    support::git_topology::repository(&root);
    fs::write(root.join("README.md"), "Fixture\n").unwrap();
    let setup = invoke(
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
            "README.md",
            "--worker-commands",
            "true",
            "--goal",
            "Retain recoverable scope",
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--json",
            "--apply",
        ],
    );
    let begin = setup["next"]["argv"][0]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|arg| arg.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let started = value(run(&root, &begin, None));
    let work = started["work"].as_str().unwrap();
    let scope = format!(
        "Valid UTF-8 scope payload with escaped bytes.\n{}",
        "\u{1}".repeat(63_000)
    );
    assert_eq!(scope.len(), 63_046);
    let scoped_output = run(&root, &form(&root, work, &started, "scoped"), Some(&scope));
    assert!(scoped_output.stdout.len() <= 256 * 1024);
    let scoped = value(scoped_output);
    let handoff = &scoped["recipientHandoff"];
    assert_eq!(handoff["state"], "section_reads_required", "{scoped}");
    assert_eq!(scoped["effectiveAction"]["requiresDetail"], true);
    assert_eq!(scoped["effectiveAction"]["state"], "action");
    assert!(handoff["meaning"]
        .as_str()
        .unwrap()
        .contains("Stop if its Work or binding differs"));
    let recovery = handoff["recovery"]["command"].as_array().unwrap();
    assert_eq!(recovery[1], "work");
    assert_eq!(recovery[2], "next");
    assert!(recovery.iter().any(|argument| argument == "--full"));
    let args = recovery
        .iter()
        .skip(1)
        .map(|argument| argument.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let full = value(run(&root, &args, None));
    let current = &full["next"]["current"];
    let binding = current["binding"].as_str().unwrap();
    assert_eq!(binding, handoff["binding"]);
    assert_eq!(full["recipientHandoff"]["state"], "section_reads_required");
    assert_eq!(full["effectiveAction"]["requiresDetail"], true);
    assert_eq!(full["effectiveAction"]["state"], "action");
    assert_eq!(full["effectiveAction"]["kind"], "spawn");
    assert_eq!(full["effectiveAction"]["actorAction"], "host");
    let compact_output = run(
        &root,
        &["work", "next", work, "--json"]
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect::<Vec<_>>(),
        None,
    );
    assert!(compact_output.stdout.len() <= 8192);
    let compact = value(compact_output);
    assert_eq!(
        compact["recipientHandoff"]["state"],
        "section_reads_required"
    );
    assert_eq!(compact["recipientHandoff"]["binding"], binding);
    assert_eq!(
        compact["recipientHandoff"]["recovery"]["command"],
        Value::Array(recovery.clone())
    );
    assert_eq!(compact["effectiveAction"]["requiresDetail"], true);
    assert_eq!(compact["effectiveAction"]["state"], "action");
    assert_eq!(compact["effectiveAction"]["kind"], "spawn");
    assert_eq!(compact["effectiveAction"]["actorAction"], "host");
    assert!(compact["effectiveAction"]["source"].is_object());
    let resumed = invoke(&root, &["work", "resume", "--json"]);
    assert_eq!(resumed["status"], "resumed");
    assert_eq!(resumed["work"], work);
    assert_eq!(
        resumed["recipientHandoff"]["state"],
        "section_reads_required"
    );
    assert_eq!(
        resumed["recipientHandoff"]["recovery"]["command"],
        Value::Array(recovery.clone())
    );
    let action = invoke(
        &root,
        &["work", "detail", work, "--view", "action", "--json"],
    );
    assert_eq!(
        action["recipientHandoff"]["state"],
        "section_reads_required"
    );
    assert_eq!(action["effectiveAction"]["requiresDetail"], true);
    assert_eq!(action["effectiveAction"]["state"], "action");
    let old_page = current["details"]["evidence"]["command"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|argument| argument.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let ledger = root.join(".exitbind/runs");
    let snapshot = || {
        let mut files = fs::read_dir(&ledger)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        files.sort();
        files
            .into_iter()
            .filter(|path| path.is_file())
            .map(|path| (path.clone(), fs::read(path).unwrap()))
            .collect::<Vec<_>>()
    };
    let read_sections = |current: &Value| {
        let binding = current["binding"].as_str().unwrap();
        for name in ["assignment", "evidence", "recipient", "tasks"] {
            let mut route = current["details"][name].clone();
            let mut bytes = Vec::new();
            let mut digest = Value::Null;
            loop {
                let command = route["command"].as_array().unwrap();
                assert_eq!(command[0], env!("CARGO_BIN_EXE_exitbind"));
                let argv = command
                    .iter()
                    .skip(1)
                    .map(|argument| argument.as_str().unwrap().to_owned())
                    .collect::<Vec<_>>();
                let output = run(&root, &argv, None);
                assert!(output.stdout.len() <= 64 * 1024);
                let page = value(output);
                assert_eq!(page["work"], work);
                assert_eq!(page["section"], name);
                assert_eq!(page["binding"], binding);
                assert_eq!(page["offset"], bytes.len());
                assert_eq!(page["pageComplete"], true);
                if digest.is_null() {
                    digest = page["sectionSha256"].clone();
                }
                assert_eq!(page["sectionSha256"], digest);
                let part = support::page_bytes(&page);
                assert_eq!(page["bytes"], part.len());
                bytes.extend(part);
                if page["next"].is_null() {
                    assert_eq!(page["totalBytes"], bytes.len());
                    break;
                }
                route = page["next"].clone();
            }
            assert_eq!(digest, format!("{:x}", Sha256::digest(&bytes)));
            let section: Value = serde_json::from_slice(&bytes).unwrap();
            if name == "evidence" {
                let artifact = &section["items"][0]["artifact"];
                let mut expected_hex = String::with_capacity(scope.len() * 2);
                for byte in scope.as_bytes() {
                    write!(&mut expected_hex, "{byte:02x}").unwrap();
                }
                assert_eq!(artifact["contentHex"], expected_hex);
                assert_eq!(artifact["contentText"], scope);
                assert_eq!(
                    artifact["sha256"],
                    format!("{:x}", Sha256::digest(scope.as_bytes()))
                );
            }
        }
    };
    let before_reads = snapshot();
    read_sections(current);
    assert_eq!(snapshot(), before_reads);
    let after = value(run(&root, &args, None));
    assert_eq!(after["next"]["current"]["binding"], binding);
    assert_eq!(after["recipientHandoff"]["state"], "section_reads_required");
    let permit = &after["next"]["current"]["actionForm"]["beforeEditing"]["command"]["argv"];
    let mut permit = permit
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|argument| argument.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    for argument in &mut permit {
        if argument == "<OPERATION>" {
            *argument = "Apply the recovered scope".into();
        }
    }
    let allowed = value(run(&root, &permit, None));
    assert_eq!(allowed["allowed"], true);
    let next = invoke(&root, &["work", "next", work, "--full", "--json"]);
    assert_ne!(next["next"]["current"]["binding"], binding);
    let after_permit = snapshot();
    assert!(!run(&root, &old_page, None).status.success());
    assert_eq!(snapshot(), after_permit);
    assert_eq!(next["recipientHandoff"]["state"], "section_reads_required");
    assert!(next["next"]["current"]["actionForm"]["currentGrant"].is_object());
    let choices = next["next"]["current"]["actionForm"]["choices"]
        .as_array()
        .unwrap();
    let completed = choices
        .iter()
        .find(|choice| choice["label"] == "completed")
        .unwrap();
    let command = completed["command"]["argv"].as_array().unwrap();
    assert!(command
        .iter()
        .any(|argument| argument == "--current-binding"));
    assert!(command
        .iter()
        .any(|argument| argument == &next["next"]["current"]["binding"]));
    let mut returned = command
        .iter()
        .skip(1)
        .map(|argument| argument.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    for argument in &mut returned {
        if argument == "<REASON>" {
            *argument = "Completed the recovered assignment".into();
        }
    }
    let before_return_reads = snapshot();
    read_sections(&next["next"]["current"]);
    assert_eq!(snapshot(), before_return_reads);
    let result = value(run(&root, &returned, Some("The recovered result.")));
    assert_eq!(result["outcome"], "completed");
    assert_eq!(result["effect"], "recorded");
    fs::remove_dir_all(base).unwrap();
}
