//! Public CLI regression for current, scoped advisory product context.
#![cfg(unix)]
mod support;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path, process::Stdio};

const GOAL: &str = "Adapt the activity history window and preserve scan focus";
const REGISTRY: &str = "docs/product-context.json";

fn git(root: &Path, args: &[&str]) -> String {
    let output = support::git_topology::git(root)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(root: &Path, paths: &[&str], message: &str) -> String {
    let mut add = vec!["add", "--"];
    add.extend(paths);
    git(root, &add);
    git(
        root,
        &[
            "-c",
            "user.name=Synthetic Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            message,
        ],
    );
    git(root, &["rev-parse", "HEAD"])
}

fn call(root: &Path, args: &[String], input: Option<&str>) -> Value {
    call_binary(env!("CARGO_BIN_EXE_exitbind"), root, args, input)
}

fn call_binary(binary: &str, root: &Path, args: &[String], input: Option<&str>) -> Value {
    let mut command = support::git_topology::command(binary);
    command
        .current_dir(root)
        .args(args)
        .env("EXITBIND_NO_UPDATE_CHECK", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .unwrap();
    if let Some(input) = input {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "command {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn cli(root: &Path, args: &[&str]) -> Value {
    call(
        root,
        &args.iter().map(|arg| (*arg).into()).collect::<Vec<_>>(),
        None,
    )
}

fn write_json(root: &Path, name: &str, value: &Value) {
    fs::write(root.join(name), serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn decision(id: &str, state: &str, change: &str, path: &str, revision: &str) -> Value {
    json!({"id":id,"state":state,"change":change,"preserve":["Keep saved rows in order."],
           "reason":"Keep activity visible while scanning.","source":{"path":path,"commit":revision}})
}

#[test]
fn accepted_rule_and_exception_deliver_revision_bound_regressions() {
    let root = support::temp("decision regression links");
    support::git_topology::repository(&root);
    for dir in ["docs", "src", "tests", "private/tests"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    let rule = "docs/pairing.md";
    let exception = "docs/retry.md";
    let pairing_check = "tests/ambiguity-retry.test.js";
    let retry_check = "tests/layout.test.js";
    fs::write(
        root.join(rule),
        "Keep ambiguous inputs waiting. [Choice regression](../tests/ambiguity-retry.test.js#L2)\n",
    )
    .unwrap();
    fs::write(
        root.join(exception),
        concat!(
            "<!-- [Single-line comment](../tests/invalid.test.js) -->\n",
            "<!--\n",
            "[Multiline comment](../tests/invalid.test.js)\n",
            "-->\n",
            "````markdown\n",
            "```\n",
            "[Backtick fence](../tests/invalid.test.js)\n",
            "````\n",
            "   ~~~markdown\n",
            "[Tilde fence](../tests/invalid.test.js)\n",
            "   ~~~\n",
            "Retry the retained input using the chosen profile. ",
            "[Explicit retry regression](../tests/layout.test.js#L1001) ",
            "<!-- [Inline comment](../tests/invalid.test.js) --> ",
            "[PRIVATE_CHECK_LABEL](../private/tests/PRIVATE_CHECK_FILE.py) ",
            "[invalid](../tests/invalid.test.js#L1-L2) ",
            "[escaping](../../tests/invalid.test.js) ",
            "[remote](https://example.invalid/tests/invalid.test.js) ",
            "[encoded](../tests/%69nvalid.test.js) ",
            "[query](../tests/invalid.test.js?query) ",
            "![image](../tests/invalid.test.js) ",
            "\\[escaped](../tests/invalid.test.js) ",
            "[outer [nested](../tests/invalid.test.js)](../tests/invalid.test.js) ",
            "`[code](../tests/invalid.test.js)` ",
            "``Inline `[code](../tests/invalid.test.js)` rest`` ",
            "[non-test](../src/profile.js)\n"
        ),
    )
    .unwrap();
    fs::write(root.join("src/profile.js"), "export const profile = {};\n").unwrap();
    fs::write(
        root.join(pairing_check),
        "// fresh input\n// chooser and persisted-state assertions\n",
    )
    .unwrap();
    let filler = "// unrelated layout assertions and comments\n".repeat(1000);
    assert!(filler.len() > 24 * 1024);
    fs::write(
        root.join(retry_check),
        format!("{filler}// explicit retry must not ask a second time\n"),
    )
    .unwrap();
    fs::write(root.join("tests/invalid.test.js"), "// unrelated\n").unwrap();
    for index in 0..30 {
        fs::write(
            root.join(format!("tests/retry-{index:02}.test.js")),
            "// nearby retry smoke that accepts a prompt\n",
        )
        .unwrap();
    }
    fs::write(
        root.join("private/tests/PRIVATE_CHECK_FILE.py"),
        "PRIVATE_CHECK_CONTENT",
    )
    .unwrap();
    let approved = commit(
        &root,
        &["docs", "src", "tests"],
        "Approved pairing behavior",
    );
    let private = commit(&root, &["private"], "Independent local artifact");
    let pairing_blob = git(
        &root,
        &["rev-parse", &format!("{approved}:{pairing_check}")],
    );
    let retry_blob = git(&root, &["rev-parse", &format!("{approved}:{retry_check}")]);

    let ask = "Make retry from detail work like retry in Settings";
    cli(
        &root,
        &[
            "setup",
            "--mode",
            "portable",
            "--root",
            ".",
            "--scope",
            "lead,worker,reviewer",
            "--observe",
            "docs,src,tests",
            "--write",
            "src",
            "--commands",
            "test -s src/profile.js",
            "--goal",
            ask,
            "--check-command",
            "test -s src/profile.js",
            "--review-policy",
            "required",
            "--skip-skills",
            "--apply",
            "--json",
        ],
    );
    let mut config: Value =
        serde_json::from_slice(&fs::read(root.join("exitbind.json")).unwrap()).unwrap();
    config["project"]["productContext"] = json!({"sourcePath":REGISTRY});
    write_json(&root, "exitbind.json", &config);
    let mut registry = json!({"version":1,"topics":[{
        "id":"pairing","keywords":["retry"],"decisions":[
            decision("choice-rule", "accepted", "Require a choice on fresh ambiguity.", rule, &approved),
            decision("retry-exception", "accepted", "Reuse the chosen profile for deliberate retry.", exception, &approved)
        ]
    }]});
    let choices = &mut registry["topics"][0]["decisions"];
    choices[0]["source"]["line"] = json!(1);
    choices[1]["source"]["line"] = json!(12);
    write_json(&root, REGISTRY, &registry);

    let lead = cli(&root, &["project", "context", "--task", ask, "--json"]);
    let context = &lead["productContext"];
    assert_eq!(context["state"], "current", "{context}");
    let topic = &context["topics"][0];
    let expected_checks = json!([
        {"state":"current","references":[{"file":pairing_check,"commit":approved,"blob":pairing_blob,"line":2}]},
        {"state":"current","references":[{"file":retry_check,"commit":approved,"blob":retry_blob,"line":1001}]}
    ]);
    let actual = |view: &Value| {
        view["topics"][0]["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|choice| choice["regressionChecks"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(json!(actual(context)), expected_checks, "{context}");
    let clues = topic["sourceClues"]["focusedChecks"]["paths"]
        .as_array()
        .unwrap();
    assert_eq!(clues.len(), 3);
    assert!(!clues.contains(&json!(retry_check)));
    assert!(!clues.contains(&json!(pairing_check)));
    assert!(context.to_string().len() <= 4096);
    assert!(!context.to_string().contains(&private));
    assert!(!context.to_string().contains("PRIVATE_CHECK"));

    let mut other_line = registry.clone();
    for non_prose in [1, 3, 7, 10] {
        other_line["topics"][0]["decisions"][1]["source"]["line"] = json!(non_prose);
        write_json(&root, REGISTRY, &other_line);
        let response = cli(&root, &["project", "context", "--task", ask, "--json"]);
        let observed = actual(&response["productContext"]);
        assert_eq!(observed[0], expected_checks[0]);
        assert!(observed[1].is_null(), "{non_prose}: {response}");
    }

    // Grow valid independent decision text until the core projection still
    // fits but the optional check fields would make the entire view overflow.
    let mut padded = registry.clone();
    let mut core = context.clone();
    for index in 0..2 {
        let projected = &mut core["topics"][0]["decisions"][index];
        projected
            .as_object_mut()
            .unwrap()
            .remove("regressionChecks");
        let requirements = json!([
            "Keep the existing connection details. ".repeat(5),
            "Preserve the prior inspection state. ".repeat(5),
            "Retain the selected profile only after success. ".repeat(5)
        ]);
        projected["preserve"] = requirements.clone();
        padded["topics"][0]["decisions"][index]["preserve"] = requirements;
    }
    let mut padding = 3995 - core.to_string().len();
    for decision in padded["topics"][0]["decisions"].as_array_mut().unwrap() {
        for field in ["change", "reason"] {
            let original = decision[field].as_str().unwrap();
            let size = padding.min(512 - original.len());
            decision[field] = json!(format!("{original}{}", "x".repeat(size)));
            padding -= size;
        }
    }
    assert_eq!(padding, 0);
    write_json(&root, REGISTRY, &padded);
    let response = cli(&root, &["project", "context", "--task", ask, "--json"]);
    let bounded = &response["productContext"];
    assert_eq!(bounded["state"], "current", "{bounded}");
    let decisions = bounded["topics"][0]["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 2);
    for (rendered, recorded) in decisions
        .iter()
        .zip(padded["topics"][0]["decisions"].as_array().unwrap())
    {
        assert_eq!(rendered["id"], recorded["id"]);
        assert_eq!(rendered["change"], recorded["change"]);
        assert!(rendered.get("regressionChecks").is_none());
    }
    assert_eq!(bounded["topics"][0]["sourceClues"]["coverage"], "partial");
    assert_eq!(bounded.to_string().len(), 3995);
    let mut hashed = bounded.clone();
    let digest = hashed
        .as_object_mut()
        .unwrap()
        .remove("selectionSha256")
        .unwrap();
    assert_eq!(digest, format!("{:x}", Sha256::digest(hashed.to_string())));

    let mut required_only_overflow = padded;
    for index in 0..3 {
        let mut extra = decision(
            &format!("required-{index}"),
            "accepted",
            &"c".repeat(512),
            rule,
            &approved,
        );
        extra["reason"] = json!("r".repeat(512));
        extra["preserve"] = json!(vec!["p".repeat(256); 5]);
        required_only_overflow["topics"][0]["decisions"]
            .as_array_mut()
            .unwrap()
            .push(extra);
    }
    write_json(&root, REGISTRY, &required_only_overflow);
    let overflow = cli(&root, &["project", "context", "--task", ask, "--json"]);
    assert_eq!(
        overflow["productContext"],
        json!({"state":"unavailable","reason":"matching product context exceeds the delivery bound"})
    );
    write_json(&root, REGISTRY, &registry);

    let start = cli(
        &root,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            ask,
            "--check-command",
            "test -s src/profile.js",
            "--review-policy",
            "required",
            "--standalone",
            "--detail",
        ],
    );
    assert_eq!(start["recipientContext"]["productContext"], *context);
    let work = start["work"].as_str().unwrap();
    let scope = start["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    let scoped = scope["command"]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|arg| {
            arg.as_str()
                .unwrap()
                .replace("<REASON>", "Scoped profile pairing")
        })
        .collect::<Vec<_>>();
    let assigned = call(
        &root,
        &scoped,
        Some("Apply the request to the second entry point."),
    );
    assert_eq!(assigned["effect"], "recorded", "{assigned}");
    let worker = cli(&root, &["work", "detail", work, "--json"]);
    assert_eq!(worker["recipient"]["role"], "worker", "{worker}");
    assert_eq!(worker["recipientContext"]["productContext"], *context);
    if assigned["currentDelivery"]["requiredContentComplete"] == true {
        assert_eq!(
            assigned["currentDelivery"]["instructions"]["productContext"],
            *context
        );
    }

    // Changing a test in Git removes its current reference on resume, while
    // the separate ambiguity rule and its check are still current.
    fs::write(root.join(retry_check), "// different committed behavior\n").unwrap();
    commit(
        &root,
        &["tests/layout.test.js"],
        "Change the linked retry test",
    );
    let resumed = cli(&root, &["work", "resume", "--json"]);
    assert_eq!(resumed["work"], work, "{resumed}");
    let worker = cli(&root, &["work", "detail", work, "--json"]);
    let current = &worker["recipientContext"]["productContext"];
    assert_eq!(actual(current)[0], expected_checks[0]);
    assert_eq!(
        actual(current)[1],
        json!({"state":"unavailable","references":[]})
    );
    assert_ne!(current["selectionSha256"], context["selectionSha256"]);

    // A changed decision note must not keep presenting a still-identical test
    // as the current regression for that decision.
    fs::write(root.join(rule), "Hold this decision for revision.\n").unwrap();
    commit(&root, &[rule], "Change the approved pairing note");
    let lead = cli(&root, &["project", "context", "--task", ask, "--json"]);
    assert_eq!(
        actual(&lead["productContext"])[0],
        json!({"state":"unavailable","references":[]})
    );

    config["agents"]["lead"]["observe"] = json!(["docs", "src", pairing_check]);
    write_json(&root, "exitbind.json", &config);
    let lead = cli(&root, &["project", "context", "--task", ask, "--json"]);
    assert!(actual(&lead["productContext"])[1].is_null());
    assert!(!lead.to_string().contains(retry_check));
    registry["topics"][0]["decisions"][0]["state"] = json!("superseded");
    write_json(&root, REGISTRY, &registry);
    let lead = cli(&root, &["project", "context", "--task", ask, "--json"]);
    assert!(actual(&lead["productContext"])[0].is_null());
    let unrelated = cli(
        &root,
        &[
            "project",
            "context",
            "--task",
            "Shorten the label",
            "--json",
        ],
    );
    assert!(unrelated.get("productContext").is_none());
}

#[test]
fn optional_companion_clues_yield_before_required_decisions() {
    let root = support::temp("product context companion pressure");
    support::git_topology::repository(&root);
    for directory in ["docs", "src", "tests"] {
        fs::create_dir(root.join(directory)).unwrap();
    }
    fs::write(
        root.join("docs/rule.md"),
        "Ask when pairing is ambiguous.\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/exception.md"),
        "Reuse a deliberate retry.\n",
    )
    .unwrap();
    fs::write(root.join("src/profile.js"), "export const profile = {};\n").unwrap();
    let paths = (0..4)
        .map(|index| format!("tests/pairing-{index}-{}.test.js", "x".repeat(190)))
        .collect::<Vec<_>>();
    for path in &paths {
        fs::write(root.join(path), "// pairing baseline\n").unwrap();
    }
    let base = commit(&root, &["docs", "src", "tests"], "Pairing baseline");
    for path in &paths {
        fs::write(root.join(path), "// pairing changed\n").unwrap();
    }
    let head = commit(&root, &["tests"], "Pairing changes");
    let goal = "Preserve pairing";
    cli(
        &root,
        &[
            "setup",
            "--mode",
            "portable",
            "--root",
            ".",
            "--scope",
            "lead,worker,reviewer",
            "--observe",
            "docs,src,tests",
            "--write",
            "src",
            "--commands",
            "true",
            "--goal",
            goal,
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--skip-skills",
            "--apply",
            "--json",
        ],
    );
    let mut config: Value =
        serde_json::from_slice(&fs::read(root.join("exitbind.json")).unwrap()).unwrap();
    config["project"]["productContext"] = json!({"sourcePath": REGISTRY});
    write_json(&root, "exitbind.json", &config);
    let mut registry = json!({"version":1,"topics":[{
        "id":"pairing", "keywords":["pairing"], "decisions":[
            decision("rule", "accepted", "Ask on ambiguity.", "docs/rule.md", &base),
            decision("exception", "accepted", "Reuse on deliberate retry.", "docs/exception.md", &base)
        ]
    }]});
    write_json(&root, REGISTRY, &registry);
    let plain = cli(&root, &["project", "context", "--task", goal, "--json"]);
    let expected = plain["productContext"]["topics"][0]["decisions"].clone();
    assert_eq!(expected.as_array().unwrap().len(), 2);

    for count in [1, 4] {
        registry["topics"][0]["companions"] = json!(vec![json!({"base":base,"head":head}); count]);
        write_json(&root, REGISTRY, &registry);
        let response = cli(&root, &["project", "context", "--task", goal, "--json"]);
        let context = &response["productContext"];
        assert_eq!(context["state"], "current", "{count}: {context}");
        assert_eq!(context["topics"][0]["decisions"], expected, "{count}");
        assert!(serde_json::to_vec(context).unwrap().len() <= 4096);
        if count == 4 {
            assert_eq!(context["topics"][0]["sourceClues"]["state"], "unavailable");
            assert_eq!(
                context["topics"][0]["sourceClues"]["reason"],
                "optional source clues omitted at the delivery bound"
            );
        }
    }

    let started = cli(
        &root,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            goal,
            "--check-command",
            "true",
            "--review-policy",
            "required",
            "--standalone",
            "--detail",
        ],
    );
    let work = started["work"].as_str().unwrap();
    let scope = started["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    let argv = scope["command"]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|arg| match arg.as_str().unwrap() {
            "<REASON>" => "Scoped fixture".to_owned(),
            value => value.to_owned(),
        })
        .collect::<Vec<_>>();
    let assigned = call(&root, &argv, Some("Preserve both pairing decisions."));
    assert_eq!(assigned["next"]["role"], "worker");
    if assigned["currentDelivery"]["requiredContentComplete"] == true {
        let delivery = &assigned["currentDelivery"];
        assert_eq!(delivery["recipient"]["role"], "worker");
        assert_eq!(
            delivery["recipient"]["assignment"],
            assigned["next"]["assignment"]
        );
        assert_eq!(
            delivery["instructions"]["productContext"]["topics"][0]["decisions"],
            expected
        );
    } else {
        let route = [
            &assigned["full"],
            &assigned["recovery"],
            &assigned["transportCompletion"]["recovery"],
        ]
        .into_iter()
        .find(|route| route["readOnly"] == true && route["command"].is_array())
        .unwrap_or_else(|| panic!("no complete worker detail route: {assigned}"));
        let command = route["command"].as_array().unwrap();
        assert_eq!(command[0], env!("CARGO_BIN_EXE_exitbind"));
        let args = command
            .iter()
            .skip(1)
            .map(|arg| arg.as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        let detail = call(&root, &args, None);
        assert_eq!(detail["work"], work);
        assert_eq!(detail["binding"], assigned["current"]["binding"]);
        assert_eq!(detail["recipient"]["role"], "worker");
        assert_eq!(
            detail["recipient"]["assignment"],
            assigned["next"]["assignment"]
        );
        assert_eq!(
            detail["recipientContext"]["productContext"]["topics"][0]["decisions"],
            expected
        );
    }

    registry["topics"][0]["decisions"][1]["source"]["commit"] = json!("0".repeat(40));
    write_json(&root, REGISTRY, &registry);
    let missing = cli(&root, &["project", "context", "--task", goal, "--json"]);
    let unavailable = &missing["productContext"]["topics"][0]["decisions"][1];
    assert_eq!(unavailable["id"], "exception");
    assert_eq!(unavailable["state"], "source_unavailable");
    assert!(unavailable.get("change").is_none());

    config["agents"]["lead"]["observe"] = json!([REGISTRY, "docs/rule.md", "src", "tests"]);
    write_json(&root, "exitbind.json", &config);
    let narrowed = cli(&root, &["project", "context", "--task", goal, "--json"]);
    let narrowed = &narrowed["productContext"];
    assert_eq!(
        narrowed["topics"][0]["decisions"].as_array().unwrap().len(),
        1
    );
    assert!(!narrowed.to_string().contains("exception"));
    assert!(!narrowed.to_string().contains("Reuse on deliberate retry"));
}

#[test]
fn current_product_decisions_and_companion_checks_reach_the_assigned_worker() {
    let root = support::temp("scoped product context");
    support::git_topology::repository(&root);
    for dir in ["docs", "src", "tests", "local-only"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    fs::write(
        root.join("docs/request.md"),
        "Irrelevant project guidance.\n".repeat(1200) + "Authorized activity history\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/independent.md"),
        "Authorized scan focus
",
    )
    .unwrap();
    let source_prefix = "// inert source filler, not a decision\n".repeat(850);
    let browser_test_prefix = "// inert browser test filler\n".repeat(1050);
    let write_activity = |line: &str| {
        fs::write(
            root.join("src/activity.js"),
            format!("{source_prefix}{line}\n"),
        )
        .unwrap();
    };
    write_activity("export let history = [];");
    fs::write(
        root.join("tests/window.test.js"),
        "// exercise the activity history window\n",
    )
    .unwrap();
    fs::write(
        root.join("local-only/request.md"),
        "PRIVATE_PRODUCT_CONTEXT_SENTINEL",
    )
    .unwrap();
    let base = commit(
        &root,
        &["docs", "src", "tests", "local-only"],
        "Synthetic activity baseline",
    );
    write_activity("export let history = []; // activity history opener");
    for index in 0..26 {
        fs::write(
            root.join(format!("docs/{index:02}.txt")),
            "Unrelated changes; UX and scan focus are incidental comments.\n",
        )
        .unwrap();
    }
    let opener = commit(&root, &["docs", "src"], "Move the history opener");
    git(&root, &["checkout", "-q", "--detach", &base]);
    write_activity("export let history = []; // scan focus");
    fs::write(
        root.join("tests/delayed.test.js"),
        format!("{browser_test_prefix}// delayed scan focus regression\n"),
    )
    .unwrap();
    let focus = commit(&root, &["src", "tests"], "Guard delayed scan focus");
    // The selected comparison contains public-to-this-recipient B plus
    // private-only tip C. C itself cannot be a recipient revision clue.
    fs::write(root.join("local-only/request.md"), "PRIVATE_TIP_SENTINEL").unwrap();
    let private_tip = commit(
        &root,
        &["local-only"],
        "Private-only tip after a scoped fix",
    );
    git(&root, &["checkout", "-q", "--detach", &base]);
    fs::write(root.join("local-only/request.md"), "PRIVATE_BASE_SENTINEL").unwrap();
    let private_base = commit(
        &root,
        &["local-only"],
        "Private-only base beside the scoped edit",
    );
    git(&root, &["checkout", "-q", "--detach", &base]);
    fs::write(
        root.join("local-only/request.md"),
        "PRIVATE_COMPANION_SENTINEL",
    )
    .unwrap();
    let private = commit(&root, &["local-only"], "Unrelated local data");
    git(&root, &["checkout", "-q", "--detach", &base]);

    cli(
        &root,
        &[
            "setup",
            "--mode",
            "portable",
            "--root",
            ".",
            "--observe",
            "docs,src,tests,local-only",
            "--write",
            "src",
            "--commands",
            "test -s src/activity.js",
            "--goal",
            GOAL,
            "--check-command",
            "test -s src/activity.js",
            "--review-policy",
            "required",
            "--skip-skills",
            "--apply",
            "--json",
        ],
    );
    let mut config: Value =
        serde_json::from_slice(&fs::read(root.join("exitbind.json")).unwrap()).unwrap();
    config["project"]["productContext"] = json!({"sourcePath":REGISTRY});
    config["agents"]["lead"]["observe"] = json!(["docs", "src", "tests"]);
    config["agents"]["worker"]["observe"] = json!(["docs", "src", "tests"]);
    write_json(&root, "exitbind.json", &config);
    let mut registry = json!({"version":1,"topics":[{
        "id":"activity","keywords":["activity history","scan focus","최근 입력","최근 입력에서","UX","HTTP"],"decisions":[
            decision("UX-49","accepted","Use fifteen rows.","docs/request.md",&private_tip),
            decision("focus","accepted","Keep live scan focus.","docs/independent.md",&base),
            decision("idea","proposed","Try ten rows.","docs/request.md",&base),
            decision("old","superseded","Use an open-ended table.","docs/request.md",&base),
            decision("private","accepted","PRIVATE_PRODUCT_CONTEXT_SENTINEL","local-only/request.md",&base)
        ],
        "companions":[{"base":private_base,"head":opener},{"base":base,"head":private_tip},{"base":base,"head":private}]
    }]});
    registry["topics"][0]["decisions"][0]["source"]["line"] = json!(1201);
    write_json(&root, REGISTRY, &registry);
    let unrelated = cli(
        &root,
        &[
            "project",
            "context",
            "--task",
            "Adjust toolbar colors",
            "--json",
        ],
    );
    assert!(unrelated.get("productContext").is_none());
    for query in [
        "최근 입력 행을 늘려줘",
        "최근 입력에서 데스크톱은 15건 보이게. 기존 동작은 유지해줘.",
        "최근 입력 focus",
        "Extending activity history",
        "UX-49 부탁해",
    ] {
        let value = cli(&root, &["project", "context", "--task", query, "--json"]);
        let selected = &value["productContext"];
        assert_eq!(
            selected["topics"][0]["decisions"][0]["state"], "accepted",
            "{value}"
        );
        assert!(selected.to_string().len() <= 4096);
    }
    for query in [
        "UX toolbar",
        "Change HTTP caching headers",
        "UX-490",
        "focus UX",
        "최근 입력해서",
        "replacing the acrylic shade",
    ] {
        let unmatched = cli(&root, &["project", "context", "--task", query, "--json"]);
        assert!(
            unmatched.get("productContext").is_none(),
            "{query}: {unmatched}"
        );
    }
    if let Ok(stable) = std::env::var("EXITBIND_R70_STABLE") {
        let mut legacy = registry.clone();
        legacy["topics"][0]["decisions"][0]["source"]
            .as_object_mut()
            .unwrap()
            .remove("line");
        write_json(&root, REGISTRY, &legacy);
        for query in [
            GOAL,
            "최근 입력 행을 늘려줘",
            "최근 입력 focus",
            "Extending activity history",
            "UX-49 부탁해",
        ] {
            let args = ["project", "context", "--task", query, "--json"].map(str::to_owned);
            for binary in [&stable, env!("CARGO_BIN_EXE_exitbind")] {
                let value = call_binary(binary, &root, &args, None);
                let context = &value["productContext"];
                let name = if binary == stable {
                    "stable"
                } else {
                    "candidate"
                };
                println!(
                    "{name} {:?}: delivered={}B decision={:?}, coverage={:?}, overlap={:?}",
                    query,
                    context.to_string().len(),
                    context["topics"][0]["decisions"][0]["state"],
                    context["topics"][0]["sourceClues"]["companions"][0]["state"],
                    context["topics"][0]["sourceClues"]["overlap"]
                );
            }
        }
        write_json(&root, REGISTRY, &registry);
    }
    let lead = cli(&root, &["project", "context", "--task", GOAL, "--json"]);
    let product = &lead["productContext"];
    assert_eq!(product["state"], "current", "{lead}");
    let topic = &product["topics"][0];
    assert_eq!(topic["decisions"].as_array().unwrap().len(), 4);
    assert_eq!(topic["decisions"][0]["state"], "accepted");
    assert_eq!(topic["decisions"][2]["state"], "proposed");
    assert_eq!(topic["decisions"][3]["state"], "superseded");
    assert!(topic["decisions"][0]["source"]["blob"].is_string());
    assert_eq!(topic["decisions"][0]["source"]["line"], 1201);
    assert_eq!(topic["decisions"][0]["source"]["commit"], base);
    let clues = &topic["sourceClues"];
    assert_eq!(clues["overlap"], json!(["src/activity.js"]));
    assert_eq!(clues["coverage"], "partial");
    assert_eq!(clues["companions"][0]["paths"][0], "src/activity.js");
    assert!(clues["companions"][0].get("base").is_none());
    assert_eq!(
        clues["companions"][0]["pathReferences"][0]["before"]["commit"],
        base
    );
    assert!(!product.to_string().contains(&private_base));
    assert_eq!(
        clues["focusedChecks"]["paths"],
        json!(["tests/window.test.js"])
    );
    assert_eq!(clues["companions"].as_array().unwrap().len(), 2);
    let comp = &clues["companions"][1];
    assert!(comp.get("head").is_none(), "{comp}");
    assert_eq!(
        comp["focusedChecks"]["paths"],
        json!(["tests/delayed.test.js"])
    );
    assert_eq!(comp["focusedChecks"]["commit"], focus);
    assert_eq!(comp["focusedChecks"]["references"][0]["commit"], focus);
    assert_eq!(comp["pathReferences"][0]["after"]["commit"], focus);
    assert!(!product.to_string().contains(&private_tip));
    assert!(!product.to_string().contains("PRIVATE_"));
    assert!(!product.to_string().contains(&private));

    // Observe the same registry with decision-document-only access. Neither
    // companion works in that narrower scope, even though their refs are valid.
    let mut narrow = config.clone();
    narrow["agents"]["lead"]["observe"] = json!(["docs/request.md", REGISTRY]);
    write_json(&root, "exitbind.json", &narrow);
    git(&root, &["checkout", "-q", "--detach", &private]);
    let scoped = cli(&root, &["project", "context", "--task", GOAL, "--json"]);
    let scoped = &scoped["productContext"];
    assert_eq!(
        scoped["topics"][0]["decisions"].as_array().unwrap().len(),
        3
    );
    for forbidden in [
        &opener,
        &focus,
        &private,
        "src/activity.js",
        "tests/delayed.test.js",
        "PRIVATE_",
    ] {
        assert!(
            !scoped.to_string().contains(forbidden),
            "{forbidden}: {scoped}"
        );
    }
    assert!(scoped["topics"][0]["sourceClues"]["focusedChecks"]
        .get("commit")
        .is_none());
    narrow["agents"]["lead"]["observe"] =
        json!(["docs/request.md", REGISTRY, "tests/window.test.js"]);
    write_json(&root, "exitbind.json", &narrow);
    let scoped = cli(&root, &["project", "context", "--task", GOAL, "--json"]);
    let context = &scoped["productContext"];
    assert!(!context.to_string().contains(&private));
    let checks = &context["topics"][0]["sourceClues"]["focusedChecks"];
    assert_eq!(checks["paths"], json!(["tests/window.test.js"]));
    assert_eq!(checks["commit"], base);
    assert_eq!(checks["references"][0]["path"], "tests/window.test.js");
    assert_eq!(checks["references"][0]["commit"], base);
    git(&root, &["checkout", "-q", "--detach", &base]);
    write_json(&root, "exitbind.json", &config);

    // The leaf entry remains in the tree but its permitted blob is absent.
    // Ordinary reads must report that honestly, without fetching anything.
    let oid = git(&root, &["rev-parse", &format!("{base}:docs/request.md")]);
    let (directory, suffix) = oid.split_at(2);
    let object = root.join(".git/objects").join(directory).join(suffix);
    let bytes = fs::read(&object).unwrap();
    fs::remove_file(&object).unwrap();
    let missing = cli(&root, &["project", "context", "--task", GOAL, "--json"]);
    fs::write(&object, bytes).unwrap();
    let missing = &missing["productContext"]["topics"][0]["decisions"][0];
    assert_eq!(missing["state"], "source_unavailable");
    assert!(missing.get("change").is_none());

    // The ordinary Work Lead can observe the synthetic private file;
    // the assigned Worker must receive the narrower path-proven result.
    let mut wide_lead = config;
    wide_lead["agents"]["lead"]["observe"] = json!(["docs", "src", "tests", "local-only"]);
    write_json(&root, "exitbind.json", &wide_lead);
    let started = cli(
        &root,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            GOAL,
            "--check-command",
            "test -s src/activity.js",
            "--review-policy",
            "required",
            "--standalone",
            "--detail",
        ],
    );
    assert!(started["recipientContext"]["productContext"]
        .to_string()
        .contains("PRIVATE_PRODUCT_CONTEXT_SENTINEL"));
    let work = started["work"].as_str().unwrap();
    let scope = started["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    let argv = scope["command"]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|arg| {
            match arg.as_str().unwrap() {
                "<REASON>" => "Scoped fixture",
                value => value,
            }
            .to_owned()
        })
        .collect::<Vec<_>>();
    let assigned = call(
        &root,
        &argv,
        Some("Preserve the current focus and saved history."),
    );
    assert!(!assigned.to_string().contains(&private_tip));
    assert!(!assigned.to_string().contains(&private_base));
    assert!(!assigned.to_string().contains("PRIVATE_"));
    assert_eq!(assigned["work"], work, "{assigned}");
    assert_eq!(assigned["effect"], "recorded", "{assigned}");
    assert_eq!(assigned["next"]["action"], "spawn", "{assigned}");
    let expected = assigned["next"]["assignment"].as_str().unwrap();
    if assigned["currentDelivery"]["requiredContentComplete"] == true {
        eprintln!("worker context delivered inline");
        let packet = &assigned["currentDelivery"];
        assert_eq!(packet["recipient"]["role"], "worker");
        assert_eq!(packet["recipient"]["assignment"], expected);
        assert_eq!(packet["context"]["scope"]["attempt"], 1);
        assert_eq!(packet["instructions"]["productContext"], *product);
    } else {
        // The bounded mutation can return a reference rather than all actor
        // bytes. Require the current permitted full route, never replay it.
        eprintln!("worker context uses the read-only current detail reference");
        let route = [
            &assigned["full"],
            &assigned["recovery"],
            &assigned["transportCompletion"]["recovery"],
        ]
        .into_iter()
        .find(|route| route["readOnly"] == true && route["command"].is_array())
        .unwrap_or_else(|| panic!("no permitted current actor detail route: {assigned}"));
        let full = route["command"].as_array().unwrap();
        let args = full
            .iter()
            .map(|arg| arg.as_str().unwrap())
            .collect::<Vec<_>>();
        assert!(args
            .windows(3)
            .any(|parts| parts == ["work", "detail", work]));
        let packet = cli(&root, &args[1..]);
        assert_eq!(packet["recipient"]["role"], "worker");
        assert_eq!(packet["recipient"]["assignment"], expected);
        assert_eq!(packet["recipientContext"]["productContext"], *product);
        let next = cli(&root, &["work", "next", work, "--full"]);
        assert_eq!(next["next"]["assignment"], expected);
        assert_eq!(next["next"]["packet"]["attempt"], 1);
    }
    let original = cli(&root, &["work", "detail", work, "--json"]);

    fs::write(root.join("docs/request.md"), "Corrected activity history\n").unwrap();
    let correction = commit(
        &root,
        &["docs/request.md"],
        "Update the approved wide window",
    );
    registry["topics"][0]["decisions"][0] = decision(
        "wide",
        "accepted",
        "Use twelve rows.",
        "docs/request.md",
        &correction,
    );
    registry["topics"][0]["decisions"][2]["source"]["path"] = json!("docs/missing.md");
    write_json(&root, REGISTRY, &registry);
    let resumed = cli(&root, &["work", "resume", "--json"]);
    assert_eq!(resumed["work"], work, "{resumed}");
    let detail = cli(&root, &["work", "detail", work, "--json"]);
    let current = &detail["recipientContext"]["productContext"];
    assert_ne!(current["selectionSha256"], product["selectionSha256"]);
    assert_eq!(
        current["topics"][0]["decisions"][0]["change"],
        "Use twelve rows."
    );
    assert_eq!(
        current["topics"][0]["decisions"][1]["change"],
        "Keep live scan focus."
    );
    assert_eq!(
        current["topics"][0]["decisions"][2]["state"],
        "source_unavailable"
    );
    assert!(!current.to_string().contains("Try ten rows."));
    assert!(!current.to_string().contains("Use fifteen rows."));
    assert!(!current.to_string().contains(&private_tip));
    assert!(!current.to_string().contains(&private_base));
    assert!(!current.to_string().contains("PRIVATE_TIP_SENTINEL"));
    assert_eq!(
        current["topics"][0]["sourceClues"]["companions"][1]["focusedChecks"]["references"][0]
            ["commit"],
        focus
    );
    assert!(!detail.to_string().contains(&private_tip));
    assert!(!detail.to_string().contains(&private_base));
    assert!(!detail.to_string().contains("PRIVATE_"));
    assert_eq!(detail["recipient"]["role"], "worker");
    assert_eq!(detail["recipient"]["assignment"], expected);
    assert_eq!(
        original["contextIdentity"]["evidenceContentSha256"],
        detail["contextIdentity"]["evidenceContentSha256"]
    );
    fs::remove_file(root.join(REGISTRY)).unwrap();
    let unavailable = cli(&root, &["work", "detail", work, "--json"]);
    assert_eq!(
        unavailable["recipientContext"]["productContext"]["state"],
        "unavailable"
    );

    // Create a real depth-one local clone, not a mocked history response.
    // C already contains the allowed decision blob, but no parent is present
    // to prove when those bytes were introduced. C itself is private-only.
    git(
        &root,
        &["update-ref", "refs/heads/fixture-shallow-tip", &private_tip],
    );
    let temp = support::temp("shallow product context");
    let clone = temp.join("checkout");
    let url = format!("file://{}", root.display());
    let output = support::git_topology::command("git")
        .args([
            "clone",
            "--quiet",
            "--depth",
            "1",
            "--branch",
            "fixture-shallow-tip",
            &url,
        ])
        .arg(&clone)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        git(&clone, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), private_tip);
    let nominal_blob = git(
        &clone,
        &["rev-parse", &format!("{private_tip}:docs/request.md")],
    );
    assert_ne!(nominal_blob, "");
    assert_eq!(git(&clone, &["cat-file", "-t", &nominal_blob]), "blob");
    cli(
        &clone,
        &[
            "setup",
            "--mode",
            "portable",
            "--root",
            ".",
            "--observe",
            "docs/**,src/**,tests/**",
            "--write",
            "src",
            "--commands",
            "git diff --check",
            "--goal",
            GOAL,
            "--check-command",
            "git diff --check",
            "--review-policy",
            "required",
            "--skip-skills",
            "--apply",
            "--json",
        ],
    );
    let mut cfg: Value =
        serde_json::from_slice(&fs::read(clone.join("exitbind.json")).unwrap()).unwrap();
    cfg["project"]["productContext"] = json!({"sourcePath":REGISTRY});
    cfg["agents"]["lead"]["observe"] = json!(["docs/**", "src/**", "tests/**"]);
    write_json(&clone, "exitbind.json", &cfg);
    let mut shallow_registry = json!({"version":1,"topics":[{
        "id":"activity","keywords":["activity history"],"decisions":[
            decision("UX-49","accepted","Show the wide activity window.","docs/request.md",&private_tip)],
        "companions":[{"base":focus,"head":private_tip}]}]});
    write_json(&clone, REGISTRY, &shallow_registry);
    let assert_shallow = |packet: &Value, context: &Value| {
        assert_eq!(
            context["topics"][0]["decisions"][0]["state"], "source_unavailable",
            "{packet}"
        );
        assert_eq!(
            context["topics"][0]["sourceClues"]["state"], "unavailable",
            "{packet}"
        );
        assert!(!packet.to_string().contains(&private_tip));
        assert!(!packet.to_string().contains("PRIVATE_TIP_SENTINEL"));
    };
    let lead = cli(&clone, &["project", "context", "--task", GOAL, "--json"]);
    assert_shallow(&lead, &lead["productContext"]);
    let start = cli(
        &clone,
        &[
            "work",
            "begin",
            "change",
            "--goal",
            GOAL,
            "--check-command",
            "git diff --check",
            "--review-policy",
            "required",
            "--standalone",
            "--detail",
        ],
    );
    let work = start["work"].as_str().unwrap();
    let scope = start["actionForms"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|choice| choice["label"] == "scoped")
        .unwrap();
    let args = scope["command"]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|arg| {
            match arg.as_str().unwrap() {
                "<REASON>" => "Scope the shallow fixture.",
                value => value,
            }
            .to_owned()
        })
        .collect::<Vec<_>>();
    let issued = call(&clone, &args, Some("Preserve current activity behavior."));
    let assignment = issued["next"]["assignment"].as_str().unwrap();
    let full = cli(&clone, &["work", "detail", work, "--json"]);
    assert_eq!(full["recipient"]["assignment"], assignment);
    assert_eq!(full["recipient"]["role"], "worker");
    assert_shallow(&full, &full["recipientContext"]["productContext"]);
    shallow_registry["topics"][0]["decisions"][0]["change"] = json!("Show 12 wide rows.");
    write_json(&clone, REGISTRY, &shallow_registry);
    let resumed = cli(&clone, &["work", "resume", "--json"]);
    assert_eq!(resumed["work"], work);
    assert_eq!(resumed["next"]["assignment"], assignment);
    let detail = cli(&clone, &["work", "detail", work, "--json"]);
    assert_eq!(detail["recipient"]["assignment"], assignment);
    assert_shallow(&detail, &detail["recipientContext"]["productContext"]);
    assert_eq!(
        git(&clone, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
}
