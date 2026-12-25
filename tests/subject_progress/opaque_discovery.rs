use super::*;

#[test]
fn opaque_oracle_binds_public_operands_to_the_fixture_and_their_roles() {
    let fixture = Fixture::new_single();
    let other = Fixture::new_single();
    let executable = fs::canonicalize(env!("CARGO_BIN_EXE_exitbind")).unwrap();
    let config = fs::canonicalize(fixture.root.join("exitbind.json")).unwrap();
    let other_config = fs::canonicalize(other.root.join("exitbind.json")).unwrap();
    assert!(
        serde_json::from_slice::<Value>(&fs::read(&other_config).unwrap())
            .unwrap()
            .is_object()
    );
    let exe = executable.to_str().unwrap();
    let cfg = config.to_str().unwrap();
    let valid = serde_json::json!({"effectiveAction": {"detail": {"command":
        [exe, "work", "detail", "smw_example", "--config", cfg]}}});
    assert_opaque_envelope(&valid, &fixture.root);

    // Bounded forms can omit either invocation operand or the entire route.
    for route in [
        serde_json::json!([exe, "work", "detail", "smw_example", "--config"]),
        serde_json::json!(["work", "detail", "smw_example", "--config", cfg]),
        serde_json::json!(["work", "detail", "smw_example", "--config"]),
        Value::Null,
    ] {
        let mut bounded = valid.clone();
        bounded["effectiveAction"]["detail"]["command"] = route;
        assert_opaque_envelope(&bounded, &fixture.root);
    }

    let rejects = |label: &str, value: &Value, expected: &str| {
        let error = std::panic::catch_unwind(|| assert_opaque_envelope(value, &fixture.root))
            .expect_err(label);
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(message.contains(expected), "{label}: {message}");
    };
    let mut forged_executable = valid.clone();
    forged_executable["effectiveAction"]["detail"]["command"][0] = serde_json::json!("/bin/sh");
    assert!(std::path::Path::new("/bin/sh").is_file());
    rejects(
        "different existing executable",
        &forged_executable,
        "command executable differs",
    );
    let alias_text = format!(
        "{}/./{}",
        executable.parent().unwrap().display(),
        executable.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(fs::canonicalize(&alias_text).unwrap(), executable);
    let mut spelling_alias = valid.clone();
    spelling_alias["effectiveAction"]["detail"]["command"][0] = serde_json::json!(alias_text);
    rejects(
        "different executable spelling",
        &spelling_alias,
        "command executable differs",
    );

    let mut forged_config = valid.clone();
    forged_config["effectiveAction"]["detail"]["command"][5] = serde_json::json!(other_config);
    rejects(
        "different valid configuration",
        &forged_config,
        "command config differs",
    );

    let mut misplaced = valid.clone();
    misplaced["effectiveAction"]["detail"]["command"][1] = serde_json::json!(exe);
    rejects(
        "copied executable in another argument",
        &misplaced,
        "misplaced invocation operand",
    );
    let mut neighbor = valid.clone();
    neighbor["effectiveAction"]["detail"]["unknown"] = serde_json::json!(cfg);
    rejects(
        "configuration copied to unknown field",
        &neighbor,
        "misplaced invocation operand",
    );
    let object_index = serde_json::json!({"effectiveAction":{"detail":{"command":{"0":exe}}}});
    rejects(
        "object key cannot impersonate index",
        &object_index,
        "misplaced invocation operand",
    );
    let slash_key = serde_json::json!({"effectiveAction/detail/command":[exe]});
    rejects(
        "slash key cannot impersonate path",
        &slash_key,
        "misplaced invocation operand",
    );
    let mut unknown = valid.clone();
    unknown["effectiveAction"]["detail"]["unknown"] = serde_json::json!("state/hidden");
    rejects("neighboring private marker", &unknown, "leaked state/");
    let warning = serde_json::json!({"effectiveAction":{"warnings":[{"nextAction":{"command":[exe,"work","detail","smw_example","--config",cfg]}}]}});
    assert_opaque_envelope(&warning, &fixture.root);
    let mut warning_neighbor = warning;
    warning_neighbor["effectiveAction"]["warnings"][0]["nextAction"]["unknown"] =
        serde_json::json!(cfg);
    rejects(
        "unknown warning neighbor",
        &warning_neighbor,
        "misplaced invocation operand",
    );

    let private = fixture.root.join(".exitbind");
    fs::create_dir_all(&private).unwrap();
    fs::write(private.join("hidden"), b"private").unwrap();
    let alias = fixture.root.join("public-alias");
    std::os::unix::fs::symlink(&private, &alias).unwrap();
    let mut private_path = valid.clone();
    private_path["unknown"] = serde_json::json!(private.join("hidden"));
    rejects("direct private root", &private_path, "exposed private path");
    let mut private_alias = valid.clone();
    private_alias["unknown"] = serde_json::json!(alias.join("hidden"));
    rejects(
        "symlink into private root",
        &private_alias,
        "exposed private path",
    );
    let mut missing_child = valid.clone();
    missing_child["unknown"] = serde_json::json!(alias.join("not-created"));
    rejects(
        "missing child through private alias",
        &missing_child,
        "exposed private path",
    );
    let dangling = fixture.root.join("dangling-alias");
    std::os::unix::fs::symlink(private.join("not-created"), &dangling).unwrap();
    let mut dangling_alias = valid.clone();
    dangling_alias["unknown"] = serde_json::json!(dangling);
    rejects(
        "dangling alias into private root",
        &dangling_alias,
        "exposed private path",
    );
    let cycle_a = fixture.root.join("cycle-a");
    let cycle_b = fixture.root.join("cycle-b");
    std::os::unix::fs::symlink("cycle-b", &cycle_a).unwrap();
    std::os::unix::fs::symlink("cycle-a", cycle_b).unwrap();
    let mut cycle = valid;
    cycle["unknown"] = serde_json::json!(cycle_a);
    rejects("unresolved alias loop", &cycle, "unresolved alias");
}

#[test]
fn opaque_oracle_checks_recipient_handoff_read_routes() {
    let fixture = Fixture::new_single();
    let executable = fs::canonicalize(env!("CARGO_BIN_EXE_exitbind")).unwrap();
    let config = fs::canonicalize(fixture.root.join("exitbind.json")).unwrap();
    let work = format!("smw_{}", "a".repeat(64));
    let binding = "b".repeat(64);
    let token = format!("o1-{}-u", "c".repeat(64));
    let mut value = serde_json::json!({
        "work":work, "binding":binding, "recipient":{"agent":"worker"},
        "recipientHandoff":{"version":1,"state":"conditional_read","readOnly":true,
            "command":{"argv":[executable,"work","detail",work,"--context",token,
                "--json","--config",config],
                "sameExecutableRequired":false,"sameConfigRequired":false}}
    });
    assert_opaque_envelope(&value, &fixture.root);
    let mut compact = value.clone();
    compact.as_object_mut().unwrap().remove("binding");
    compact["current"] = serde_json::json!({"binding":binding});
    assert_opaque_envelope(&compact, &fixture.root);
    let mut full_next = value.clone();
    full_next.as_object_mut().unwrap().remove("binding");
    full_next["next"] = serde_json::json!({"current":{"binding":binding}});
    assert_opaque_envelope(&full_next, &fixture.root);
    let rejects = |label: &str, value: &Value| {
        assert!(
            std::panic::catch_unwind(|| assert_opaque_envelope(value, &fixture.root)).is_err(),
            "forged {label} was accepted"
        );
    };
    let mut wrong_executable = value.clone();
    wrong_executable["recipientHandoff"]["command"]["argv"][0] = serde_json::json!("/bin/sh");
    rejects("handoff executable", &wrong_executable);
    let mut wrong_config = value.clone();
    *wrong_config["recipientHandoff"]["command"]["argv"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap() = serde_json::json!("/tmp/other-config.json");
    rejects("handoff configuration", &wrong_config);
    let mut wrong_work = value.clone();
    wrong_work["recipientHandoff"]["command"]["argv"][3] = serde_json::json!("smw_other");
    rejects("handoff Work", &wrong_work);
    let mut mutation = value.clone();
    mutation["recipientHandoff"]["command"]["argv"][2] = serde_json::json!("return");
    rejects("handoff mutation", &mutation);
    let mut unknown_neighbor = value.clone();
    unknown_neighbor["recipientHandoff"]["unknown"] = serde_json::json!(config);
    rejects("handoff neighbor", &unknown_neighbor);
    let mut bad_token = value.clone();
    bad_token["recipientHandoff"]["command"]["argv"][5] = serde_json::json!("o1-invalid-u");
    rejects("handoff context token", &bad_token);
    let mut not_read_only = value.clone();
    not_read_only["recipientHandoff"]["readOnly"] = serde_json::json!(false);
    rejects("handoff read-only flag", &not_read_only);

    value["recipientHandoff"] = serde_json::json!({"version":1,"state":"section_reads_required",
        "binding":binding,"recovery":{"readOnly":true,"sameExecutableRequired":false,
        "sameConfigRequired":false,"command":[executable,"work","next",work,"--full",
            "--json","--config",config]}});
    assert_opaque_envelope(&value, &fixture.root);
    let mut wrong_binding = value.clone();
    wrong_binding["recipientHandoff"]["binding"] = serde_json::json!("d".repeat(64));
    rejects("section binding", &wrong_binding);
    let mut recovery_mutation = value.clone();
    recovery_mutation["recipientHandoff"]["recovery"]["command"][2] = serde_json::json!("return");
    rejects("recovery mutation", &recovery_mutation);
    let mut bounded = value.clone();
    bounded["recipientHandoff"]["recovery"] = serde_json::json!({"readOnly":true,
        "sameExecutableRequired":true,"sameConfigRequired":true,
        "command":["work","next",work,"--full","--json","--config"]});
    assert_opaque_envelope(&bounded, &fixture.root);

    let reference = format!("ref:work-section:v2:{binding}:evidence:0");
    value["recipientHandoff"] = serde_json::json!({"version":1,"state":"required_context_missing",
        "recovery":{"readOnly":true,"sameExecutableRequired":false,
        "sameConfigRequired":false,"reference":reference,
        "command":[executable,"work","expand",work,reference,"--json","--config",config]}});
    assert_opaque_envelope(&value, &fixture.root);
    let mut wrong_reference = value.clone();
    wrong_reference["recipientHandoff"]["recovery"]["command"][4] =
        serde_json::json!(format!("ref:work-section:v2:{}:evidence:0", "d".repeat(64)));
    rejects("evidence binding", &wrong_reference);
    value["recipientHandoff"]["recovery"] = serde_json::json!({"readOnly":true,
        "sameExecutableRequired":false,"sameConfigRequired":false,
        "command":[executable,"work","detail",work,"--view","action","--json","--config",config]});
    assert_opaque_envelope(&value, &fixture.root);
    value["recipientHandoff"]["recovery"] = serde_json::json!({"readOnly":true,
        "sameExecutableRequired":false,"sameConfigRequired":false,
        "command":[executable,"profile","worker","--config",config]});
    assert_opaque_envelope(&value, &fixture.root);
    value["recipientHandoff"]["recovery"]["command"][2] = serde_json::json!("other-agent");
    rejects("profile recipient", &value);
}

#[test]
fn opaque_oracle_binds_full_detail_to_the_current_work() {
    let fixture = Fixture::new_single();
    let other = Fixture::new_single();
    let executable = fs::canonicalize(env!("CARGO_BIN_EXE_exitbind")).unwrap();
    let config = fs::canonicalize(fixture.root.join("exitbind.json")).unwrap();
    let other_config = fs::canonicalize(other.root.join("exitbind.json")).unwrap();
    let work = "smw_example";
    let binding = "current-binding";
    let valid = serde_json::json!({
        "work": work,
        "current": {"binding": binding},
        "full": {
            "readOnly": true,
            "binding": binding,
            "sameExecutableRequired": false,
            "sameConfigRequired": false,
            "command": [executable, "work", "detail", work, "--json", "--config", config]
        }
    });
    assert_opaque_envelope(&valid, &fixture.root);
    let mut defaults = valid.clone();
    let full = defaults["full"].as_object_mut().unwrap();
    full.remove("sameExecutableRequired");
    full.remove("sameConfigRequired");
    defaults["routeDefaults"] = serde_json::json!({
        "sameExecutableRequired": false,
        "sameConfigRequired": false
    });
    assert_opaque_envelope(&defaults, &fixture.root);

    let rejects = |label: &str, value: &Value| {
        assert!(
            std::panic::catch_unwind(|| assert_opaque_envelope(value, &fixture.root)).is_err(),
            "forged {label} was accepted"
        );
    };
    let mut wrong_executable = valid.clone();
    wrong_executable["full"]["command"][0] = serde_json::json!("/bin/sh");
    rejects("executable", &wrong_executable);
    let mut wrong_config = valid.clone();
    wrong_config["full"]["command"][6] = serde_json::json!(other_config);
    rejects("configuration", &wrong_config);
    let mut wrong_work = valid.clone();
    wrong_work["full"]["command"][3] = serde_json::json!("smw_other");
    rejects("Work", &wrong_work);
    let mut wrong_binding = valid.clone();
    wrong_binding["full"]["binding"] = serde_json::json!("other-binding");
    rejects("binding", &wrong_binding);
    let mut writable = valid.clone();
    writable["full"]["readOnly"] = serde_json::json!(false);
    rejects("read-only marker", &writable);
    let mut wrong_verb = valid.clone();
    wrong_verb["full"]["command"][2] = serde_json::json!("return");
    rejects("command", &wrong_verb);
    let mut wrong_flag = defaults.clone();
    wrong_flag["full"]["sameConfigRequired"] = serde_json::json!(true);
    rejects("explicit flag overriding defaults", &wrong_flag);
    let mut neighbor = valid.clone();
    neighbor["full"]["unknown"] = serde_json::json!(config);
    rejects("unknown neighbor", &neighbor);
    let nested = serde_json::json!({
        "currentDelivery": {"complete": false, "reason": "fixture",
            "full": {"command": valid["full"]["command"].clone()}}
    });
    rejects("nested full route", &nested);
    let private = fixture.root.join(".exitbind");
    fs::create_dir_all(&private).unwrap();
    let alias = fixture.root.join("full-private-alias");
    std::os::unix::fs::symlink(&private, &alias).unwrap();
    let mut private_neighbor = valid;
    private_neighbor["full"]["unknown"] = serde_json::json!(alias.join("missing"));
    rejects("private neighbor alias", &private_neighbor);
}

#[test]
fn opaque_oracle_validates_typed_delivery_without_trusting_its_neighbors() {
    let fixture = Fixture::new_single();
    let started = fixture.value(
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "typed delivery boundary",
            "--check-command",
            "true",
        ],
        None,
    );
    assert_opaque_envelope(&started, &fixture.root);
    let rejects = |value: &Value| {
        assert!(
            std::panic::catch_unwind(|| assert_opaque_envelope(value, &fixture.root)).is_err(),
            "forged typed delivery was accepted"
        );
    };

    let mut bad_partial_binding = started.clone();
    bad_partial_binding["currentDelivery"]["binding"] = serde_json::json!("forged");
    rejects(&bad_partial_binding);
    let mut bad_partial_recipient = started.clone();
    bad_partial_recipient["currentDelivery"]["recipient"] = serde_json::json!({"actor":"foreign"});
    rejects(&bad_partial_recipient);
    let mut bad_partial_identity = started.clone();
    bad_partial_identity["currentDelivery"]["contextIdentity"]["recipientSha256"] =
        serde_json::json!("0".repeat(64));
    rejects(&bad_partial_identity);

    // A complete delivery uses the explicit detail contract. Exercise its
    // typed boundary separately from the ordinary partial actor projection.
    let work = started["work"].as_str().unwrap();
    let direct = fixture.value(&["work", "detail", work, "--json"], None);
    assert_eq!(direct["kind"], "work_detail");
    assert_eq!(direct["complete"], true);
    let mut typed = started.clone();
    typed["currentDelivery"] = direct;
    assert_opaque_envelope(&typed, &fixture.root);

    let mut bad_binding = typed.clone();
    bad_binding["currentDelivery"]["binding"] = serde_json::json!("forged");
    rejects(&bad_binding);
    let mut bad_transport = typed.clone();
    bad_transport["currentDelivery"]["transport"]["exact"] = serde_json::json!(false);
    rejects(&bad_transport);
    let mut bad_profile = typed.clone();
    bad_profile["currentDelivery"]["recipientContext"]["profile"]["path"] =
        serde_json::json!("exitbind.json");
    rejects(&bad_profile);
    let mut bad_content = typed.clone();
    bad_content["currentDelivery"]["recipientContext"]["profile"]["content"] =
        serde_json::json!("different profile");
    rejects(&bad_content);
    let mut bad_checker = typed.clone();
    bad_checker["currentDelivery"]["sections"]["assignment"]["checkPreparation"]["path"] =
        serde_json::json!(fixture.root.join("exitbind.json"));
    rejects(&bad_checker);

    let mut bad_executable = typed.clone();
    bad_executable["currentDelivery"]["actionForms"]["choices"][0]["command"]["argv"][0] =
        serde_json::json!("/bin/sh");
    rejects(&bad_executable);
    let mut bad_config = typed.clone();
    let argv = bad_config["currentDelivery"]["actionForms"]["choices"][0]["command"]["argv"]
        .as_array_mut()
        .unwrap();
    *argv.last_mut().unwrap() = serde_json::json!("/tmp/other-config.json");
    rejects(&bad_config);
    let mut misplaced = typed.clone();
    misplaced["currentDelivery"]["unknown"] = serde_json::json!(fixture.root.join("exitbind.json"));
    rejects(&misplaced);
    let mut forged_exact = typed.clone();
    forged_exact["currentDelivery"]["unknown"] = serde_json::json!({"exact":true});
    rejects(&forged_exact);
    let mut memory_transport = typed.clone();
    memory_transport["currentDelivery"]["recipientContext"]["guidance"]["unknown"] =
        serde_json::json!({"ledgerPath":"private/transport"});
    rejects(&memory_transport);

    let private = fixture.root.join(".exitbind");
    let aliases = support::temp("typed-delivery-aliases");
    let alias = aliases.join("typed-private-alias");
    std::os::unix::fs::symlink(private, &alias).unwrap();
    let mut private_alias = typed.clone();
    private_alias["currentDelivery"]["unknown"] = serde_json::json!(alias.join("missing"));
    rejects(&private_alias);
    let cycle_a = aliases.join("typed-cycle-a");
    let cycle_b = aliases.join("typed-cycle-b");
    std::os::unix::fs::symlink("typed-cycle-b", &cycle_a).unwrap();
    std::os::unix::fs::symlink("typed-cycle-a", cycle_b).unwrap();
    let mut cycle = typed.clone();
    cycle["currentDelivery"]["unknown"] = serde_json::json!(cycle_a);
    rejects(&cycle);

    // A verified evidence body can mention a private-looking string as data;
    // its typed content is compared with the current direct evidence.
    let work = started["work"].as_str().unwrap();
    let assignment = started["next"]["assignment"].as_str().unwrap();
    let scoped = fixture.value(
        &["work", "return", work, assignment, "--outcome", "scoped"],
        Some(b"scope mentions .exitbind as ordinary evidence\n"),
    );
    assert_opaque_envelope(&scoped, &fixture.root);
    assert_eq!(scoped["currentDelivery"]["kind"], "work_actor_context");
    assert_eq!(scoped["currentDelivery"]["requiredContentComplete"], true);
    assert_eq!(
        scoped["currentDelivery"]["binding"],
        scoped["current"]["binding"]
    );
    let mut typed_worker = scoped.clone();
    typed_worker["currentDelivery"] = fixture.value(&["work", "detail", work, "--json"], None);
    assert!(typed_worker["currentDelivery"]["recipientHandoff"].is_object());
    assert_opaque_envelope(&typed_worker, &fixture.root);
    let mut bad_nested_handoff = typed_worker;
    bad_nested_handoff["currentDelivery"]["recipientHandoff"]["command"]["argv"][2] =
        serde_json::json!("return");
    rejects(&bad_nested_handoff);
    let mut bad_actor_work = scoped.clone();
    bad_actor_work["currentDelivery"]["work"] = serde_json::json!("smw_foreign");
    rejects(&bad_actor_work);
    let mut bad_actor_identity = scoped.clone();
    bad_actor_identity["currentDelivery"]["contextIdentity"]["evidenceContentSha256"] =
        serde_json::json!("0".repeat(64));
    rejects(&bad_actor_identity);
    let mut bad_actor_body = scoped.clone();
    bad_actor_body["currentDelivery"]["instructions"]["profile"]["content"] =
        serde_json::json!("forged profile content");
    rejects(&bad_actor_body);
    let mut bad_evidence_body = scoped.clone();
    bad_evidence_body["currentDelivery"]["evidence"]["items"][0]["artifact"]["content"] =
        serde_json::json!("forged evidence content");
    rejects(&bad_evidence_body);
    let mut bad_actor_neighbor = scoped.clone();
    bad_actor_neighbor["currentDelivery"]["instructions"]["profile"]["sourcePath"] =
        serde_json::json!("private/transport");
    rejects(&bad_actor_neighbor);
}

#[test]
fn opaque_oracle_accepts_real_bounded_producer_routes() {
    const ROUTE_BUDGET: usize = 1024;
    const MAC_PATH_LIMIT: usize = 1024;
    const STATE_PATH_HEADROOM: usize = 256;
    const STATE_FILENAME_HEADROOM: usize = 64;
    let base = support::temp("opaque-route-fallback");
    let mut root = base.join("state");
    // Quotes cost one filesystem byte and two JSON bytes. Pad only as much as
    // this actual config operand needs to exceed the serialized route budget.
    let config_json_bytes = loop {
        let config = root.join("exitbind.json");
        let bytes = serde_json::to_vec(config.to_str().expect("UTF-8 config path"))
            .unwrap()
            .len();
        if bytes > ROUTE_BUDGET {
            break bytes;
        }
        let quotes = ((ROUTE_BUDGET + 2 - bytes) / 2).min(200);
        assert!(
            (1..255).contains(&quotes),
            "invalid component size: {quotes}"
        );
        root.push("\"".repeat(quotes));
    };
    let config = root.join("exitbind.json");
    let root_bytes = root.as_os_str().len();
    let config_bytes = config.as_os_str().len();
    assert!(
        config_json_bytes > ROUTE_BUDGET,
        "config JSON: {config_json_bytes} B"
    );
    assert!(
        root_bytes + STATE_PATH_HEADROOM < MAC_PATH_LIMIT && config_bytes < MAC_PATH_LIMIT,
        "fixture paths leave insufficient Mac PATH_MAX headroom: root={root_bytes} B, \
         config={config_bytes} B, config JSON={config_json_bytes} B, \
         state reserve={STATE_PATH_HEADROOM} B, base={}",
        base.display()
    );
    eprintln!("route fixture: root={root_bytes} B, config={config_bytes} B, config JSON={config_json_bytes} B");
    fs::create_dir_all(&root).unwrap();
    let executable = env!("CARGO_BIN_EXE_exitbind");
    let init = support::git_topology::command(executable)
        .args(["init", "--mode", "portable", "--root"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(init.status.success(), "{init:?}");
    let call = |args: &[&str], input: Option<&[u8]>| {
        let mut command = support::git_topology::command(executable);
        command
            .current_dir(&root)
            .args(args)
            .arg("--config")
            .arg(&config);
        let output = if let Some(input) = input {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            child.wait_with_output().unwrap()
        } else {
            command.output().unwrap()
        };
        assert!(output.status.success(), "{args:?}: {output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let started = call(
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "bounded route",
            "--check-command",
            "true",
        ],
        None,
    );
    assert_opaque_envelope(&started, &root);
    let work = started["work"].as_str().unwrap();
    let assignment = started["next"]["assignment"].as_str().unwrap();
    let scoped = call(
        &["work", "return", work, assignment, "--outcome", "scoped"],
        Some(b"scope"),
    );
    assert_opaque_envelope(&scoped, &root);
    let full_argv = scoped["full"]["command"]
        .as_array()
        .expect("the current full detail route must be complete")
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        full_argv,
        [
            executable,
            "work",
            "detail",
            work,
            "--json",
            "--config",
            config.to_str().unwrap(),
        ]
    );
    let detailed = support::git_topology::command(full_argv[0])
        .current_dir(&root)
        .args(&full_argv[1..])
        .output()
        .unwrap();
    assert!(detailed.status.success(), "{detailed:?}");
    let detailed: Value = serde_json::from_slice(&detailed.stdout).unwrap();
    assert_eq!(detailed["kind"], "work_detail");
    assert_eq!(detailed["complete"], true);
    assert_eq!(detailed["work"], scoped["work"]);
    assert_eq!(detailed["binding"], scoped["current"]["binding"]);
    let continuation = &scoped["continuation"];
    for field in ["sameConfigRequired", "sameExecutableRequired"] {
        assert_eq!(
            continuation
                .get(field)
                .or_else(|| scoped["routeDefaults"].get(field))
                .and_then(Value::as_bool),
            Some(false),
            "{scoped}"
        );
    }
    let argv = continuation["command"]
        .as_array()
        .expect("the current continuation must be complete")
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(argv[0], executable);
    assert_eq!(argv[argv.len() - 2], "--config");
    assert_eq!(argv[argv.len() - 1], config.to_str().unwrap());
    let continued = support::git_topology::command(argv[0])
        .current_dir(&root)
        .args(&argv[1..])
        .output()
        .unwrap();
    assert!(continued.status.success(), "{continued:?}");

    let mut state_paths = vec![root.join(".exitbind")];
    let mut longest_state_path = 0;
    while let Some(path) = state_paths.pop() {
        let bytes = path.as_os_str().len();
        longest_state_path = longest_state_path.max(bytes);
        assert!(
            bytes + STATE_FILENAME_HEADROOM < MAC_PATH_LIMIT,
            "generated state path is {bytes} B with {STATE_FILENAME_HEADROOM} B reserved: {}",
            path.display()
        );
        if fs::symlink_metadata(&path).unwrap().is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                state_paths.push(entry.unwrap().path());
            }
        }
    }
    eprintln!("longest generated state path: {longest_state_path} B");
}

#[test]
fn successful_work_envelopes_are_opaque_and_expandable() {
    let fixture = Fixture::new_single();
    let started = fixture.value(
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "opaque successful envelope",
            "--check-command",
            "printf out; printf err >&2",
        ],
        None,
    );
    assert_opaque_envelope(&started, &fixture.root);
    let work = started["work"].as_str().unwrap().to_owned();
    let history_id = started["next"]["packet"]["context"]["expansions"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let expanded_history = fixture.call(&["work", "expand", &work, &history_id], None);
    assert!(expanded_history.status.success(), "{expanded_history:?}");

    let scoped = fixture.value(
        &[
            "work",
            "return",
            &work,
            started["next"]["assignment"].as_str().unwrap(),
            "--outcome",
            "scoped",
        ],
        Some(b"scope"),
    );
    assert_opaque_envelope(&scoped, &fixture.root);
    let worker = fixture.value(&["work", "next", &work], None);
    assert_opaque_envelope(&worker, &fixture.root);
    let completed = fixture.value(
        &[
            "work",
            "return",
            &work,
            worker["next"]["assignment"].as_str().unwrap(),
            "--outcome",
            "completed",
        ],
        Some(b"implementation"),
    );
    assert_opaque_envelope(&completed, &fixture.root);
    let checked = fixture.value(&["work", "check", &work], None);
    assert_opaque_envelope(&checked, &fixture.root);
    let current = fixture.value(&["work", "next", &work], None);
    let log_id = current["next"]["packet"]["context"]["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|item| item.get("checkLogRef"))
        .and_then(|reference| reference["id"].as_str())
        .unwrap()
        .to_owned();
    let expanded_log = fixture.call(&["work", "expand", &work, &log_id], None);
    assert!(expanded_log.status.success(), "{expanded_log:?}");
    let expanded_log: Value = serde_json::from_slice(&expanded_log.stdout).unwrap();
    assert_eq!(expanded_log["stdout"]["contentHex"], "6f7574");
    assert_eq!(expanded_log["stderr"]["contentHex"], "657272");

    let resumed = fixture.value(&["work", "resume"], None);
    assert_eq!(resumed["status"], "resumed");
    assert_opaque_envelope(&resumed, &fixture.root);
    let packet_path = fixture.root.join(".exitbind/residual.json");
    fs::write(
        &packet_path,
        serde_json::to_vec(&resumed["residual"]).unwrap(),
    )
    .unwrap();
    let packet_path = packet_path.to_str().unwrap();
    let validated = fixture.value(&["work", "validate", &work, "--packet", packet_path], None);
    assert_opaque_envelope(&validated, &fixture.root);
    assert_eq!(validated["result"], "usable");
}

#[test]
fn work_discovery_diagnostics_are_table_driven_and_fail_closed() {
    for case in [
        "drift",
        "artifact_drift",
        "memory_drift",
        "profile_drift",
        "ambiguity",
        "corruption",
        "explicit",
        "stale",
    ] {
        match case {
            "drift" => {
                let fixture = Fixture::new_single();
                let begin = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic drift",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let work = begin["work"].as_str().unwrap();
                // The strict config warning below is the legacy contract.
                support::unmark_work(&fixture.root, work);
                let ledger = fixture.ledger(work);
                let before = fs::read(fixture.root.join(&ledger)).unwrap();
                let config = fixture.root.join("exitbind.json");
                let mut bytes = fs::read(&config).unwrap();
                bytes.push(b'\n');
                fs::write(&config, bytes).unwrap();
                let output = fixture.call(&["work", "next", work, "--json"], None);
                assert!(
                    output.status.success(),
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(
                    value["next"]["warnings"][0]["classification"],
                    "config_drift"
                );
                assert_eq!(value["effect"], "no-change");
                assert_opaque_reference(&value["reference"], serde_json::json!({"work": work}));
                assert_eq!(value["nextAction"]["type"], "continue");
                assert_eq!(value["nextAction"]["safe"], true);
                assert_eq!(fs::read(fixture.root.join(&ledger)).unwrap(), before);
                assert_opaque_envelope(&value, &fixture.root);
            }
            "artifact_drift" => {
                let fixture = Fixture::new_single();
                let begin = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic artifact drift",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let work = begin["work"].as_str().unwrap().to_owned();
                fixture.value(
                    &[
                        "work",
                        "return",
                        &work,
                        begin["next"]["assignment"].as_str().unwrap(),
                        "--outcome",
                        "scoped",
                    ],
                    Some(b"scope"),
                );
                let worker = fixture.value(&["work", "next", &work], None);
                fixture.value(
                    &[
                        "work",
                        "return",
                        &work,
                        worker["next"]["assignment"].as_str().unwrap(),
                        "--outcome",
                        "completed",
                    ],
                    Some(b"worker result"),
                );
                let ledger = fixture.ledger(&work);
                let artifact = fs::read_to_string(fixture.root.join(&ledger))
                    .unwrap()
                    .lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .find(|event| event["action"] == "submit" && event["role"] == "worker")
                    .and_then(|event| event["artifact"]["path"].as_str().map(str::to_owned))
                    .unwrap();
                fs::write(fixture.root.join(&artifact), b"changed artifact").unwrap();
                let before = fs::read(fixture.root.join(&ledger)).unwrap();
                let output = fixture.call(&["work", "next", &work, "--json"], None);
                assert!(
                    output.status.success(),
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(
                    value["next"]["warnings"][0]["classification"],
                    "artifact_drift"
                );
                assert_eq!(value["effect"], "no-change");
                assert_eq!(value["nextAction"]["type"], "continue");
                assert_eq!(value["nextAction"]["safe"], true);
                assert_eq!(fs::read(fixture.root.join(&ledger)).unwrap(), before);
                assert_opaque_envelope(&value, &fixture.root);
            }
            "memory_drift" => {
                let fixture = Fixture::new_single();
                let config_path = fixture.root.join("exitbind.json");
                let mut config: Value =
                    serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
                config["memory"] = serde_json::json!({
                    "root": ".exitbind/memory",
                    "maxItems": 8,
                    "maxBytes": 32768,
                    "protocolScopes": ["invariants"],
                    "syntheticScopes": ["synthetic"]
                });
                config["agents"]["lead"]["memoryRead"] = serde_json::json!(["invariants"]);
                config["agents"]["lead"]["crossContext"] = serde_json::json!("protocol-only");
                config["agents"]["worker"]["memoryWrite"] = serde_json::json!(["invariants"]);
                config["agents"]["worker"]["memoryReview"] = serde_json::json!(["invariants"]);
                config["agents"]["lead"]["memoryPromote"] = serde_json::json!(["invariants"]);
                fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
                fs::write(fixture.root.join("memory.md"), b"accepted invariant\n").unwrap();
                fs::create_dir_all(fixture.root.join(".exitbind/memory")).unwrap();
                for args in [
                    vec![
                        "memory",
                        "propose",
                        "worker",
                        "memory.md",
                        "--scope",
                        "invariants",
                        "--ledger",
                        ".exitbind/memory/invariant.jsonl",
                    ],
                    vec![
                        "memory",
                        "review",
                        "worker",
                        ".exitbind/memory/invariant.jsonl",
                    ],
                    vec![
                        "memory",
                        "promote",
                        "lead",
                        ".exitbind/memory/invariant.jsonl",
                    ],
                ] {
                    let output = fixture.call(&args, None);
                    assert!(output.status.success(), "{args:?}: {output:?}");
                }
                let begin = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic memory drift",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let work = begin["work"].as_str().unwrap().to_owned();
                // The memory_drift warning below is the legacy contract.
                support::unmark_work(&fixture.root, &work);
                let ledger = fixture.ledger(&work);
                let before = fs::read(fixture.root.join(&ledger)).unwrap();
                fs::write(fixture.root.join("memory.md"), b"changed memory\n").unwrap();
                let output = fixture.call(&["work", "next", &work, "--json"], None);
                assert!(
                    output.status.success(),
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(
                    value["next"]["warnings"][0]["classification"],
                    "memory_drift"
                );
                assert_eq!(value["effect"], "no-change");
                assert_eq!(value["nextAction"]["type"], "continue");
                assert_eq!(value["nextAction"]["safe"], true);
                assert_eq!(fs::read(fixture.root.join(&ledger)).unwrap(), before);
                assert_opaque_envelope(&value, &fixture.root);
            }
            "profile_drift" => {
                let fixture = Fixture::new_single();
                let begin = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic profile drift",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let work = begin["work"].as_str().unwrap();
                // The profile_drift warning below is the legacy contract.
                support::unmark_work(&fixture.root, work);
                let config: Value =
                    serde_json::from_slice(&fs::read(fixture.root.join("exitbind.json")).unwrap())
                        .unwrap();
                let profile = config["agents"]["lead"]["profile"].as_str().unwrap();
                fs::remove_file(fixture.root.join(profile)).unwrap();
                let ledger = fixture.ledger(work);
                let before = fs::read(fixture.root.join(&ledger)).unwrap();
                let output = fixture.call(&["work", "resume", "--json"], None);
                assert!(
                    output.status.success(),
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(value["status"], "resumed");
                assert_eq!(
                    value["next"]["warnings"][0]["classification"],
                    "profile_drift"
                );
                assert_eq!(fs::read(fixture.root.join(&ledger)).unwrap(), before);
                assert_opaque_envelope(&value, &fixture.root);
            }
            "ambiguity" => {
                let fixture = Fixture::new_single();
                let first = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic one",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let second = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic two",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let first = fixture.pin_work(
                    first["work"].as_str().unwrap(),
                    "smw_ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
                );
                let second = fixture.pin_work(
                    second["work"].as_str().unwrap(),
                    "smw_0000000000000000000000000000000000000000000000000000000000000001",
                );
                let ledgers = [fixture.ledger(&first), fixture.ledger(&second)];
                // Diagnose the legacy discovery path: no current-work focus.
                fs::remove_file(fixture.root.join(".exitbind/current-work.json")).unwrap();
                let before = ledgers
                    .iter()
                    .map(|ledger| fs::read(fixture.root.join(ledger)).unwrap())
                    .collect::<Vec<_>>();
                let value = fixture.value(&["work", "resume", "--json"], None);
                let repeat = fixture.value(&["work", "resume", "--json"], None);
                assert_eq!(value.to_string(), repeat.to_string());
                assert_eq!(value["status"], "ambiguous");
                assert_eq!(value["reason"]["code"], "ambiguous_candidates");
                assert_eq!(value["effect"], "no-change");
                assert_eq!(value["nextAction"]["type"], "choose_explicit_handle");
                assert_eq!(value["nextAction"]["safe"], true);
                let mut expected = vec![serde_json::json!(first), serde_json::json!(second)];
                expected.sort_by_key(Value::to_string);
                assert_eq!(
                    value["works"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|candidate| candidate["work"].clone())
                        .collect::<Vec<_>>(),
                    expected
                );
                assert_opaque_reference(
                    &value["reference"],
                    serde_json::json!({"works": expected}),
                );
                assert_opaque_envelope(&value, &fixture.root);
                for (ledger, expected) in ledgers.iter().zip(before) {
                    assert_eq!(fs::read(fixture.root.join(ledger)).unwrap(), expected);
                }
            }
            "corruption" => {
                let fixture = Fixture::new_single();
                let begin = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic corruption",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let work = begin["work"].as_str().unwrap();
                let ledger = fixture.ledger(work);
                fs::write(fixture.root.join(&ledger), b"not-json\n").unwrap();
                let output = fixture.call(&["work", "next", work, "--json"], None);
                assert_eq!(output.status.code(), Some(1));
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(value["reason"]["code"], "corrupt_ledger");
                assert_eq!(value["effect"], "no-change");
                assert_opaque_reference(&value["reference"], serde_json::json!({"work": work}));
                assert_eq!(value["nextAction"]["type"], "inspect");
                assert_eq!(value["nextAction"]["safe"], true);
                assert_opaque_envelope(&value, &fixture.root);
            }
            "explicit" => {
                let fixture = Fixture::new_single();
                let begin = fixture.value(
                    &[
                        "work",
                        "begin",
                        "change",
                        "--goal",
                        "diagnostic explicit",
                        "--check-command",
                        "true",
                    ],
                    None,
                );
                let work = begin["work"].as_str().unwrap();
                let value = fixture.value(&["work", "next", work, "--json"], None);
                assert_eq!(value["reason"]["code"], "explicit_handle");
                assert_eq!(value["effect"], "no-change");
                assert_opaque_reference(&value["reference"], serde_json::json!({"work": work}));
                assert_eq!(value["nextAction"]["type"], "continue");
                assert_eq!(value["nextAction"]["safe"], true);
                assert_opaque_envelope(&value, &fixture.root);
            }
            "stale" => {
                let fixture = Fixture::new_single();
                let work = "smw_0000000000000000000000000000000000000000000000000000000000000000";
                let output = fixture.call(&["work", "next", work, "--json"], None);
                assert_eq!(output.status.code(), Some(1));
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(value["reason"]["code"], "stale_handle");
                assert_eq!(value["effect"], "no-change");
                assert_opaque_reference(&value["reference"], serde_json::json!({"work": work}));
                assert_eq!(value["nextAction"]["type"], "inspect");
                assert_eq!(value["nextAction"]["safe"], true);
                assert_opaque_envelope(&value, &fixture.root);
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn marked_no_op_config_edit_does_not_invalidate_the_work() {
    let fixture = Fixture::new_single();
    let begin = fixture.value(
        &[
            "work",
            "begin",
            "change",
            "--goal",
            "marked diagnostic drift",
            "--check-command",
            "true",
        ],
        None,
    );
    let work = begin["work"].as_str().unwrap();
    let ledger = fixture.ledger(work);
    let before = fs::read(fixture.root.join(&ledger)).unwrap();
    let config = fixture.root.join("exitbind.json");
    let mut bytes = fs::read(&config).unwrap();
    bytes.push(b'\n');
    fs::write(&config, bytes).unwrap();
    let output = fixture.call(&["work", "next", work, "--json"], None);
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["effect"], "no-change");
    assert!(
        !value["next"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|warning| warning["classification"] == "config_drift"),
        "{value}"
    );
    assert_eq!(value["nextAction"]["type"], "continue");
    assert_eq!(fs::read(fixture.root.join(&ledger)).unwrap(), before);
}
