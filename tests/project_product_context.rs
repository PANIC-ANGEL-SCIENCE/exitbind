//! Public CLI regression for current, scoped advisory product context.
#![cfg(unix)]
mod support;

use serde_json::{json, Value};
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
    let mut command = support::git_topology::command(env!("CARGO_BIN_EXE_exitbind"));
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
fn current_product_decisions_and_companion_checks_reach_the_assigned_worker() {
    let root = support::temp("scoped product context");
    support::git_topology::repository(&root);
    for dir in ["docs", "src", "tests", "local-only"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    fs::write(
        root.join("docs/request.md"),
        "Authorized activity history
",
    )
    .unwrap();
    fs::write(
        root.join("docs/independent.md"),
        "Authorized scan focus
",
    )
    .unwrap();
    fs::write(root.join("src/activity.js"), "export let history = [];\n").unwrap();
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
    fs::write(
        root.join("src/activity.js"),
        "export let history = []; // opener\n",
    )
    .unwrap();
    let opener = commit(&root, &["src"], "Move the history opener");
    git(&root, &["checkout", "-q", "--detach", &base]);
    fs::write(
        root.join("src/activity.js"),
        "export let history = []; // scan focus\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/delayed.test.js"),
        "// delayed scan focus regression\n",
    )
    .unwrap();
    let focus = commit(&root, &["src", "tests"], "Guard delayed scan focus");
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
            "docs,src,tests",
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
    write_json(&root, "exitbind.json", &config);
    let mut registry = json!({"version":1,"topics":[{
        "id":"activity","keywords":["activity history","scan focus"],"decisions":[
            decision("wide","accepted","Use fifteen rows.","docs/request.md",&base),
            decision("focus","accepted","Keep live scan focus.","docs/independent.md",&base),
            decision("idea","proposed","Try ten rows.","docs/request.md",&base),
            decision("old","superseded","Use an open-ended table.","docs/request.md",&base),
            decision("private","accepted","PRIVATE_PRODUCT_CONTEXT_SENTINEL","local-only/request.md",&base)
        ],
        "companions":[{"base":base,"head":opener},{"base":base,"head":focus},{"base":base,"head":private}]
    }]});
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
    let lead = cli(&root, &["project", "context", "--task", GOAL, "--json"]);
    let product = &lead["productContext"];
    assert_eq!(product["state"], "current", "{lead}");
    let topic = &product["topics"][0];
    assert_eq!(topic["decisions"].as_array().unwrap().len(), 4);
    assert_eq!(topic["decisions"][0]["state"], "accepted");
    assert_eq!(topic["decisions"][2]["state"], "proposed");
    assert_eq!(topic["decisions"][3]["state"], "superseded");
    assert!(topic["decisions"][0]["source"]["blob"].is_string());
    let clues = &topic["sourceClues"];
    assert_eq!(clues["overlap"], json!(["src/activity.js"]));
    assert_eq!(
        clues["focusedChecks"]["paths"],
        json!(["tests/window.test.js"])
    );
    assert_eq!(clues["companions"].as_array().unwrap().len(), 2);
    assert_eq!(
        clues["companions"][1]["focusedChecks"],
        json!({"commit":focus,"paths":["tests/delayed.test.js"]})
    );
    assert!(!product.to_string().contains("PRIVATE_"));
    assert!(!product.to_string().contains(&private));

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
    assert_eq!(started["recipientContext"]["productContext"], *product);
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
    assert_eq!(assigned["currentDelivery"]["recipient"]["role"], "worker");
    assert_eq!(
        assigned["currentDelivery"]["instructions"]["productContext"],
        *product
    );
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
}
