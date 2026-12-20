//! R54 Step 1: `setup --apply --task-card` registers the card's step table and
//! prints the whole start path. A Lead who runs exactly the printed argv, in
//! order, has every card row mapped to the begun Work before any edit, with
//! three goal/work commands and no wrapper script for the checker.
use super::checker_derivation::Outside;
use super::*;

const CARD: &str = "# R9 task\n\nIntro table that is not the step table:\n\n| Name | Value |\n| --- | --- |\n| owner | fixture |\n\n| Step | Do | Done when |\n| --- | --- | --- |\n| 1 | Add the parser | The parser rejects empty input. |\n| 2 | Add the store | Each name is stored once. |\n| 3 | Add the report | The report shows the count. |\n\nLimits: none.\n";
const ROWS: [(&str, &str); 3] = [
    ("S1", "The parser rejects empty input."),
    ("S2", "Each name is stored once."),
    ("S3", "The report shows the count."),
];

fn shell_word(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\"'\"'"))
}

/// A fresh Git project with the card and its project check script, but no
/// Exitbind configuration yet.
fn fresh(label: &str, session: Option<&str>) -> (Project, Outside, String) {
    fresh_at(label, session, "project", "work/r9/00_TASK.md")
}

fn fresh_at(
    label: &str,
    session: Option<&str>,
    root_name: &str,
    card_path: &str,
) -> (Project, Outside, String) {
    let base = support::temp(label);
    let root = base.join(root_name);
    fs::create_dir_all(&root).unwrap();
    support::git_topology::repository(&root);
    let card = root.join(card_path);
    fs::create_dir_all(card.parent().unwrap()).unwrap();
    fs::create_dir_all(root.join("scripts")).unwrap();
    fs::write(card, CARD).unwrap();
    fs::write(
        root.join("scripts/check.sh"),
        format!("set -eu\ntest -s {}\n", shell_word(card_path)),
    )
    .unwrap();
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    let mut project = Project {
        fixture_store: root.with_file_name(format!("{name}-native-session-goals")),
        root,
        native_session: None,
        _base: base,
    };
    if let Some(identity) = session {
        project.set_native_session(identity);
    }
    let outside = Outside::new(&project);
    let script = outside.script(
        "run.sh",
        &format!(
            "set -eu\ncd {}\nexec sh ./scripts/check.sh\n",
            shell_word(project.root.to_str().unwrap())
        ),
    );
    (project, outside, format!("sh {}", shell_word(&script)))
}

fn setup(project: &Project, check: &str, apply: bool) -> Value {
    setup_at(
        project,
        check,
        apply,
        env!("CARGO_BIN_EXE_exitbind"),
        "work/r9/00_TASK.md",
        "Ship the R9 parser, store and report",
    )
}

fn setup_at(
    project: &Project,
    check: &str,
    apply: bool,
    executable: &str,
    card_path: &str,
    goal: &str,
) -> Value {
    let mut argv = [
        executable,
        "setup",
        "--json",
        "--mode",
        "portable",
        "--root",
        project.root.to_str().unwrap(),
        "--scope",
        "worker",
        "--observe",
        "scripts,work",
        "--write",
        "scripts",
        "--commands",
        "sh scripts/check.sh",
        "--check-command",
        check,
        "--goal",
        goal,
        "--review-policy",
        "required",
        "--hosts",
        "codex",
        "--skip-skills",
        "--task-card",
        card_path,
    ]
    .map(str::to_owned)
    .to_vec();
    if apply {
        argv.push("--apply".into());
    }
    let output = project.call_exact_argv(&argv);
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn printed(report: &Value) -> Vec<Vec<String>> {
    report["next"]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argv| {
            argv.as_array()
                .unwrap()
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .collect()
}

fn goal_work(argv: &[Vec<String>]) -> Vec<&Vec<String>> {
    argv.iter()
        .filter(|command| matches!(command[1].as_str(), "goal" | "work"))
        .collect()
}

fn option<'a>(argv: &'a [String], name: &str) -> Option<&'a str> {
    let index = argv.iter().position(|item| item == name)?;
    argv.get(index + 1).map(String::as_str)
}

fn exact_value(project: &Project, argv: &[String]) -> Value {
    let output = project.call_exact_argv(argv);
    assert!(output.status.success(), "{argv:?}: {output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn restored(route: &Value, invocation: &[String]) -> Vec<String> {
    let mut argv = route["command"]
        .as_array()
        .expect("advertised command")
        .iter()
        .map(|word| word.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    if route["sameExecutableRequired"] == true {
        argv.insert(0, invocation[0].clone());
    }
    if route["sameConfigRequired"] == true {
        assert_eq!(argv.last().map(String::as_str), Some("--config"));
        argv.push(option(invocation, "--config").unwrap().to_owned());
    }
    argv
}

fn filled_begin(route: &Value, invocation: &[String]) -> Vec<String> {
    restored(route, invocation)
        .into_iter()
        .map(|word| {
            if word == "<REVIEW_DECISION>" {
                "required".to_owned()
            } else {
                word
            }
        })
        .collect()
}

fn assert_source(value: &Value, goal: &str, revision: u32, card_path: &str, card: &str) {
    use sha2::{Digest, Sha256};
    assert_eq!(value["goalId"], "r9");
    assert_eq!(value["goal"], goal);
    assert_eq!(value["revision"], revision);
    assert_eq!(value["continuation"]["source"]["ref"], card_path);
    assert_eq!(value["continuation"]["source"]["text"], card);
    assert_eq!(
        value["continuation"]["source"]["sha256"],
        format!("{:x}", Sha256::digest(card.as_bytes()))
    );
}

/// Run setup with `--apply`, then exactly its printed argv in order, and
/// check every card row is mapped to the begun Work before any edit.
fn start_from_setup(project: &Project, check: &str, scope: &str) {
    let report = setup(project, check, true);
    let card = &report["next"]["taskCard"];
    assert_eq!(card["goalId"], "r9", "{report}");
    assert_eq!(card["scope"], scope, "{report}");
    assert_eq!(card["registration"]["registered"], true, "{report}");
    assert_eq!(card["registration"]["scope"], scope, "{report}");
    assert_eq!(card["checker"]["path"], "scripts/check.sh", "{report}");
    let argv = printed(&report);
    let commands = goal_work(&argv);
    assert_eq!(
        commands.len(),
        3,
        "the Lead runs three goal/work commands: {argv:?}"
    );
    assert_eq!(argv.len(), 3, "apply prints only the start path: {argv:?}");
    let verbs = commands
        .iter()
        .map(|command| (command[1].as_str(), command[2].as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        verbs,
        [("goal", "cover"), ("goal", "prepare"), ("work", "begin")]
    );
    let project_scope = scope == "project";
    for command in &commands[..2] {
        assert_eq!(
            command.contains(&"--project".to_owned()),
            project_scope,
            "{command:?}"
        );
    }
    assert_eq!(
        commands[2].contains(&"--project-goal".to_owned()),
        project_scope
    );
    for command in &commands[1..] {
        assert_eq!(
            option(command, "--requirement"),
            Some("S1,S2,S3"),
            "{command:?}"
        );
        assert_eq!(
            option(command, "--artifact"),
            Some("scripts/check.sh"),
            "{command:?}"
        );
        assert_eq!(
            option(command, "--check-command"),
            Some(check),
            "{command:?}"
        );
    }
    assert_eq!(option(commands[2], "--review-policy"), Some("required"));

    let mut work = None;
    for command in &argv {
        let output = project.call_exact_argv(command);
        assert!(output.status.success(), "{command:?}: {output:?}");
        if command[1] == "work" {
            let started: Value = serde_json::from_slice(&output.stdout).unwrap();
            work = started["work"].as_str().map(str::to_owned);
        }
    }
    let work = work.expect("the printed work begin started a Work");
    let status = project.status();
    for (id, text) in ROWS {
        let row = row(&status, id);
        assert_eq!(row["text"], text, "{status}");
        assert_eq!(row["mapped"], true, "{status}");
        assert!(
            row["support"]
                .as_array()
                .unwrap()
                .iter()
                .any(|support| support["mapping"]["work"] == work.as_str()),
            "{status}"
        );
    }
}

#[test]
fn setup_task_card_start_path_maps_every_row_under_a_native_session() {
    let (project, _outside, check) =
        fresh("setup-task-card-session", Some("r54-setup-card-session"));
    start_from_setup(&project, &check, "session");
    assert!(
        project.goal_journal().is_none(),
        "a native session registers in the session scope, not the project journal"
    );
}

#[test]
fn setup_task_card_preview_then_project_journal_start_path() {
    let (project, _outside, check) = fresh("setup-task-card-project", None);
    let preview = setup(&project, &check, false);
    let card = &preview["next"]["taskCard"];
    let rows = card["requirements"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{preview}");
    for ((id, text), row) in ROWS.iter().zip(rows) {
        assert_eq!(row["id"], *id);
        assert_eq!(row["obligation"], *text);
        assert!(CARD.contains(text));
    }
    assert!(card["registration"].is_null(), "preview registers nothing");
    let argv = printed(&preview);
    let verbs = goal_work(&argv)
        .iter()
        .map(|command| (command[1].clone(), command[2].clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        verbs,
        [
            ("goal".to_owned(), "cover".to_owned()),
            ("goal".to_owned(), "prepare".to_owned()),
            ("work".to_owned(), "begin".to_owned())
        ]
    );
    assert!(
        !project.root.join("exitbind.json").exists(),
        "preview writes no files"
    );
    start_from_setup(&project, &check, "project");
    assert!(
        project.goal_journal().is_some(),
        "no native session uses the project journal"
    );
}

#[test]
fn prepared_cover_is_bounded_and_original_expansion_refuses_a_changed_goal() {
    let (project, _outside, check) = fresh("setup-card-compact-cover", None);
    let report = setup(&project, &check, true);
    let route = printed(&report).remove(0);
    assert_eq!(option(&route, "--view"), Some("summary"));
    let covered = project.call_exact_argv(&route);
    assert!(covered.status.success(), "{covered:?}");
    let covered: Value = serde_json::from_slice(&covered.stdout).unwrap();
    assert_eq!(covered["kind"], "goal_coverage_summary");
    assert!(!covered
        .to_string()
        .contains("Intro table that is not the step table"));
    let original = covered["original"]["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let expanded = project.call_exact_argv(&original);
    assert!(expanded.status.success(), "{expanded:?}");
    let expanded: Value = serde_json::from_slice(&expanded.stdout).unwrap();
    assert_eq!(expanded["continuation"]["source"]["text"], CARD);
    let legacy = project.call(
        &["goal", "cover", "--goal-id", "r9", "--project", "--json"],
        None,
    );
    assert!(legacy.status.success(), "{legacy:?}");
    let legacy: Value = serde_json::from_slice(&legacy.stdout).unwrap();
    assert_eq!(legacy["continuation"]["source"]["text"], CARD);
    let changed = project.call(
        &[
            "goal",
            "require",
            "--goal-id",
            "r9",
            "--project",
            "--requirement",
            "S4",
            "--obligation",
            "Limits: none.",
            "--artifact",
            "work/r9/00_TASK.md",
        ],
        None,
    );
    assert!(changed.status.success(), "{changed:?}");
    let stale = project.call_exact_argv(&original);
    assert!(
        !stale.status.success(),
        "old event expansion must not return a different record"
    );
}

#[test]
fn setup_registers_unit_card_obligations_before_the_first_work() {
    let (project, _outside, check) = fresh("setup-unit-card", None);
    let card = "# Card\n\n| Unit | Proposed change | Observable completion |\n| --- | --- | --- |\n| A — Setup | Connect the start. | Prepare the first action. |\n| B — Return | Capture evidence. | Keep exact originals available. |\n";
    fs::write(project.root.join("work/r9/00_TASK.md"), card).unwrap();
    let report = setup(&project, &check, true);
    assert_eq!(report["next"]["taskCard"]["requirements"][0]["id"], "A");
    assert_eq!(
        report["next"]["taskCard"]["requirements"][1]["obligation"],
        "Keep exact originals available."
    );
    for route in printed(&report) {
        let output = project.call_exact_argv(&route);
        assert!(output.status.success(), "{route:?}: {output:?}");
    }
    let status = project.status();
    assert_eq!(row(&status, "A")["text"], "Prepare the first action.");
    assert_eq!(row(&status, "B")["mapped"], true);
}

#[test]
fn prepared_cover_uses_existing_response_budget_and_reports_omitted_rows() {
    let (project, _outside, check) = fresh("setup-large-card-summary", None);
    let mut card = String::from(
        "# Card\n\n| Unit | Proposed change | Observable completion |\n| --- | --- | --- |\n",
    );
    for n in 1..=16 {
        card.push_str(&format!(
            "| U{n} — Change | Implement | Fact {n}: {} |\n",
            "x".repeat(900)
        ));
    }
    fs::write(project.root.join("work/r9/00_TASK.md"), &card).unwrap();
    let report = setup(&project, &check, true);
    let route = printed(&report).remove(0);
    let covered = project.call_exact_argv(&route);
    assert!(covered.status.success(), "{covered:?}");
    assert!(
        covered.stdout.len() <= 8 * 1024,
        "{} bytes",
        covered.stdout.len()
    );
    assert!(
        covered.stdout.len() > 7_000,
        "coverage fixture did not approach the response limit: {} bytes",
        covered.stdout.len()
    );
    let covered: Value = serde_json::from_slice(&covered.stdout).unwrap();
    assert_eq!(covered["requirementCount"], 16);
    assert!(covered["omittedRequirements"].as_u64().unwrap() > 0);
    let original = covered["original"]["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let expanded = project.call_exact_argv(&original);
    assert!(expanded.status.success(), "{expanded:?}");
    let expanded: Value = serde_json::from_slice(&expanded.stdout).unwrap();
    assert_eq!(expanded["continuation"]["source"]["text"], card);
}

#[test]
fn implicit_project_routes_keep_scope_when_a_native_goal_shares_the_id() {
    let (mut project, _outside, check) = fresh("implicit-project-cover", None);
    let report = setup(&project, &check, true);
    let mut routes = printed(&report);
    let mut cover = routes.remove(0);
    let mut prepare = routes.remove(0);
    cover.retain(|word| word != "--project");
    prepare.retain(|word| word != "--project");

    let summary = exact_value(&project, &cover);
    let original = restored(&summary["original"], &cover);
    let before = super::setup_first_work::tree(&project.root);
    let prepared = exact_value(&project, &prepare);
    assert_eq!(prepared["contractScope"], "project");
    assert_eq!(
        prepared["selectedRequirementIds"],
        json!(["S1", "S2", "S3"])
    );
    assert_eq!(prepared["checker"]["path"], "scripts/check.sh");
    assert_eq!(super::setup_first_work::tree(&project.root), before);
    let begin = filled_begin(&prepared["beginRoute"], &prepare);

    // The native scope now has an independently registered Goal with the
    // same ID, a different source, and a different obligation.
    project.set_native_session("goal-same-id-other-context");
    let other_card = "Retain the native scope's own result.\n";
    project.file("session.md", other_card);
    project.value(
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "r9",
            "--goal",
            "Other Goal",
        ],
        None,
    );
    project.value(
        &[
            "goal",
            "require",
            "--goal-id",
            "r9",
            "--requirement",
            "N1",
            "--obligation",
            other_card.trim_end(),
            "--artifact",
            "session.md",
        ],
        None,
    );
    let native_summary = project.value(
        &["goal", "cover", "--goal-id", "r9", "--view", "summary"],
        None,
    );
    let native_original = restored(&native_summary["original"], &cover);
    let native = exact_value(&project, &native_original);
    assert_source(&native, "Other Goal", 3, "session.md", other_card);

    let project_before = super::setup_first_work::tree(&project.root);
    let native_before = project.native_store_snapshot();
    let expanded = exact_value(&project, &original);
    assert_source(
        &expanded,
        "Ship the R9 parser, store and report",
        5,
        "work/r9/00_TASK.md",
        CARD,
    );
    assert_eq!(expanded["eventSha256"], summary["eventSha256"]);
    for (row, (id, text)) in expanded["requirements"]["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .zip(ROWS)
    {
        assert_eq!(
            (row["id"].as_str(), row["text"].as_str()),
            (Some(id), Some(text))
        );
        assert_eq!(row["revision"], 1);
    }
    assert_eq!(
        expanded["requirements"]["requirements"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(super::setup_first_work::tree(&project.root), project_before);
    assert_eq!(project.native_store_snapshot(), native_before);

    let project_session = project.native_session.take();
    let wrong_scope = project.call_exact_argv(&native_original);
    assert!(!wrong_scope.status.success(), "{wrong_scope:?}");
    assert!(!String::from_utf8_lossy(&wrong_scope.stdout).contains(other_card.trim_end()));
    project.native_session = project_session;
    assert_eq!(super::setup_first_work::tree(&project.root), project_before);
    assert_eq!(project.native_store_snapshot(), native_before);

    assert_eq!(option(&begin, "--check-command"), Some(check.as_str()));
    assert_eq!(option(&begin, "--review-policy"), Some("required"));
    let started = exact_value(&project, &begin);
    let work = started["work"].as_str().unwrap();
    let token = work.strip_prefix("smw_").unwrap();
    let ledger = fs::read_to_string(
        project
            .root
            .join(format!(".exitbind/runs/work-{token}.jsonl")),
    )
    .unwrap();
    let start: Value = serde_json::from_str(ledger.lines().next().unwrap()).unwrap();
    assert_eq!(start["reviewPolicy"]["decision"], "required");
    assert_eq!(start["checkPolicy"]["command"], check);
    assert_eq!(
        project
            .run_entries()
            .iter()
            .filter(|path| path.ends_with(".jsonl"))
            .count(),
        1
    );
    assert_eq!(project.native_store_snapshot(), native_before);
    let mapped = project.value(&["goal", "status", "--project", "--json"], None);
    for (id, _) in ROWS {
        assert_eq!(row(&mapped, id)["support"][0]["mapping"]["work"], work);
    }

    let project_after = super::setup_first_work::tree(&project.root);
    let native_after = project.native_store_snapshot();
    let stale = project.call_exact_argv(&original);
    assert!(!stale.status.success(), "{stale:?}");
    let missing = project.call_exact_argv(&original[..original.len() - 1]);
    assert!(!missing.status.success(), "{missing:?}");
    let repeated = project.call_exact_argv(&begin);
    assert!(!repeated.status.success(), "{repeated:?}");
    assert_eq!(super::setup_first_work::tree(&project.root), project_after);
    assert_eq!(project.native_store_snapshot(), native_after);
}

#[cfg(target_os = "linux")]
#[test]
fn deep_quoted_goal_routes_execute_with_only_declared_transport_restoration() {
    // Linux permits this total path length and each component fits NAME_MAX.
    let deep = "경로 'root' \"path\"/".to_owned() + &("d".repeat(175) + "/").repeat(6);
    let card_path = "work/r9/자료 'source' \"card\".md";
    let goal = "목표 'one' and \"two\"";
    let obligation = "의무 'three' and \"four\".";
    let (project, _outside, check) = fresh_at("quoted-goal-route", None, &deep, card_path);
    let card = format!("# Fixture\n\n| Step | Do | Done when |\n| --- | --- | --- |\n| 1 | Check | {obligation} |\n");
    project.file(card_path, &card);
    let executable_parent = project._base.join("binary").join(&deep);
    fs::create_dir_all(&executable_parent).unwrap();
    let executable = executable_parent.join("exitbind");
    if fs::hard_link(env!("CARGO_BIN_EXE_exitbind"), &executable).is_err() {
        fs::copy(env!("CARGO_BIN_EXE_exitbind"), &executable).unwrap();
    }
    let executable = executable.to_str().unwrap();
    let report = setup_at(&project, &check, true, executable, card_path, goal);
    let printed = printed(&report);
    let cover = &printed[0];
    let config_path = project.root.join("exitbind.json");
    let config = config_path.to_str().unwrap();
    assert_eq!(
        cover,
        &[
            executable,
            "goal",
            "cover",
            "--goal-id",
            "r9",
            "--view",
            "summary",
            "--project",
            "--config",
            config,
        ]
    );
    let coverage = project.call_exact_argv(cover);
    assert!(coverage.status.success(), "{coverage:?}");
    assert!(coverage.stdout.len() <= 8192);
    let summary: Value = serde_json::from_slice(&coverage.stdout).unwrap();
    assert_eq!(summary["original"]["sameExecutableRequired"], true);
    assert_eq!(summary["original"]["sameConfigRequired"], true);
    let event = summary["eventSha256"].as_str().unwrap();
    let journal = String::from_utf8(project.goal_journal().unwrap()).unwrap();
    let sealed_event: Value = serde_json::from_str(journal.lines().last().unwrap()).unwrap();
    assert_eq!(sealed_event["eventSha256"], event);
    let original = restored(&summary["original"], cover);
    assert_eq!(
        original,
        [
            executable,
            "goal",
            "status",
            "--json",
            "--expected-sha256",
            event,
            "--project",
            "--config",
            config,
        ]
    );
    let before = super::setup_first_work::tree(&project.root);
    let expanded = exact_value(&project, &original);
    assert_source(&expanded, goal, 3, card_path, &card);
    assert_eq!(expanded["eventSha256"], event);
    let row = row(&expanded, "S1");
    assert_eq!(row["text"], obligation);
    assert_eq!(row["revision"], 1);
    assert_eq!(row["state"], "unmapped");
    assert_eq!(summary["omittedRequirements"], 0);

    let implicit_cover = &cover[..cover.len() - 2];
    let implicit = exact_value(&project, implicit_cover);
    assert_eq!(implicit["original"]["sameConfigDiscoveryRequired"], true);
    assert_eq!(implicit["original"]["sameConfigRequired"], false);
    let implicit_original = restored(&implicit["original"], implicit_cover);
    assert!(!implicit_original.iter().any(|word| word == "--config"));
    assert_source(
        &exact_value(&project, &implicit_original),
        goal,
        3,
        card_path,
        &card,
    );

    let shell = report["next"]["commands"][1].as_str().unwrap();
    let prepared = exact_value(&project, &["/bin/sh".into(), "-c".into(), shell.into()]);
    assert_eq!(prepared, exact_value(&project, &printed[1]));
    assert_eq!(prepared["checker"]["path"], "scripts/check.sh");
    assert_eq!(prepared["contractScope"], "project");
    assert_eq!(super::setup_first_work::tree(&project.root), before);
    assert_eq!(prepared["expectedGoalEventSha256"], event);
    let begin = restored(&prepared["beginRoute"], &printed[1]);
    let binding = option(&begin, "--goal-preparation").unwrap();
    assert_eq!(binding.len(), 64);
    assert_eq!(
        begin,
        [
            executable,
            "work",
            "begin",
            "change",
            "--goal-preparation",
            binding,
            "--goal-id",
            "r9",
            "--requirement",
            "S1",
            "--artifact",
            "scripts/check.sh",
            "--check-command",
            check.as_str(),
            "--review-policy",
            "<REVIEW_DECISION>",
            "--detail",
            "--project-goal",
            "--config",
            config,
        ]
    );
    eprintln!(
        "deep Goal summary: {} bytes including newline",
        coverage.stdout.len()
    );
}

#[test]
fn goal_summary_measures_the_current_omission_count_at_the_response_boundary() {
    let size = |value: &Value| serde_json::to_vec_pretty(value).unwrap().len() + 1;
    for limit_case in [8191, 8192, 8193] {
        let (project, _outside, check) = fresh("goal-summary-boundary", None);
        let config_path = project.root.join("exitbind.json");
        let config = config_path.to_str().unwrap();
        let executable = env!("CARGO_BIN_EXE_exitbind");
        let event = "0".repeat(64);
        let suffix = [
            "goal",
            "status",
            "--json",
            "--expected-sha256",
            &event,
            "--project",
            "--config",
        ];
        let full = [&[executable][..], &suffix, &[config]].concat();
        let without_config = &full[..full.len() - 1];
        let without_executable = &full[1..];
        let (argv, needs_executable, needs_config) = [
            (full.as_slice(), false, false),
            (without_config, false, true),
            (without_executable, true, false),
            (&suffix[..], true, true),
        ]
        .into_iter()
        .find(|(argv, _, _)| serde_json::to_vec(argv).unwrap().len() <= 1024)
        .unwrap();
        let mut texts = vec![format!("경계 'one' {}", "\"x".repeat(275)); 6];
        texts.push("Seventh row.".into());
        texts.resize(16, "Later row.".into());
        let source = json!({"ref":"work/r9/00_TASK.md", "sha256":"0".repeat(64)});
        let mut shape = json!({
            "kind":"goal_coverage_summary", "goalId":"r9", "coverageConfirmed":true,
            "eventSha256":event, "requirementCount":16, "omittedRequirements":9,
            "original":{"command":argv, "sameExecutableRequired":needs_executable,
                "sameConfigRequired":needs_config, "readOnly":true, "expectedEventSha256":event,
                "meaning":"complete current Goal record; a changed event is refused"},
            "requirements":texts.iter().take(7).enumerate().map(|(n,text)| json!({
                "id":format!("S{}", n + 1), "revision":1, "text":text, "source":source
            })).collect::<Vec<_>>()
        });
        let mut remaining = limit_case - size(&shape);
        for (n, text) in texts.iter_mut().take(7).enumerate() {
            let padding = remaining.min(1024 - text.len());
            text.push_str(&"x".repeat(padding));
            shape["requirements"][n]["text"] = json!(text);
            remaining -= padding;
        }
        assert_eq!(size(&shape), limit_case);
        let mut card =
            String::from("# Fixture\n\n| Step | Do | Done when |\n| --- | --- | --- |\n");
        for (n, text) in texts.iter().enumerate() {
            card.push_str(&format!("| {} | Check | {text} |\n", n + 1));
        }
        project.file("work/r9/00_TASK.md", &card);
        let cover = printed(&setup(&project, &check, true)).remove(0);
        let output = project.call_exact_argv(&cover);
        assert!(output.status.success(), "{output:?}");
        let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.stdout.len() <= 8192);
        let included = if limit_case <= 8192 {
            assert_eq!(output.stdout.len(), limit_case);
            7
        } else {
            6
        };
        assert_eq!(summary["omittedRequirements"], 16 - included);
        assert_eq!(summary["requirements"].as_array().unwrap().len(), included);
        let expanded = exact_value(&project, &restored(&summary["original"], &cover));
        assert_source(
            &expanded,
            "Ship the R9 parser, store and report",
            18,
            "work/r9/00_TASK.md",
            &card,
        );
        let decoded = expanded["continuation"]["requirements"].as_array().unwrap();
        assert_eq!(decoded.len(), texts.len());
        for (n, (requirement, expected)) in decoded.iter().zip(&texts).enumerate() {
            assert_eq!(requirement["id"], format!("S{}", n + 1));
            assert_eq!(requirement["revision"], 1);
            assert_eq!(requirement["text"].as_str(), Some(expected.as_str()));
        }
        eprintln!(
            "Goal summary from {limit_case} bytes: {} final bytes, {included} listed",
            output.stdout.len()
        );
    }
}

fn refuse_without_writes(project: &Project, argv: &[String], expected: &str) {
    let files = super::setup_first_work::tree(&project.root);
    let native = project.native_store_snapshot();
    let output = project.call_exact_argv(argv);
    assert!(!output.status.success(), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    let json_error = String::from_utf8_lossy(&output.stdout);
    assert!(
        error.contains(expected) || json_error.contains(expected),
        "{output:?}"
    );
    assert_eq!(super::setup_first_work::tree(&project.root), files);
    assert_eq!(project.native_store_snapshot(), native);
}

#[test]
fn prepared_native_begin_refuses_a_changed_goal_or_conversation_before_writes() {
    let (mut project, _outside, check) = fresh("goal-preparation-context", None);
    setup(&project, &check, true);
    let owner_goal = format!("--literal 목표 'one' \"two\" {}", "x".repeat(1100));
    project.file("owner-card.md", "Original prepared obligation.\n");
    project.file("other-card.md", "Different obligation with the same ID.\n");
    let register = |p: &Project, goal: &str, source: &str, obligation: &str| {
        p.value(
            &[
                "goal",
                "incorporate",
                "--goal-id",
                "r9",
                &format!("--goal={goal}"),
            ],
            None,
        );
        p.value(
            &[
                "goal",
                "require",
                "--goal-id",
                "r9",
                "--requirement",
                "S1",
                "--obligation",
                obligation,
                "--artifact",
                source,
            ],
            None,
        );
        p.value(&["goal", "cover", "--goal-id", "r9"], None)
    };
    project.set_native_session("prepared-original-context");
    let recorded = register(
        &project,
        &owner_goal,
        "owner-card.md",
        "Original prepared obligation.",
    );
    let config = project.root.join("exitbind.json");
    let prepare = [
        env!("CARGO_BIN_EXE_exitbind"),
        "goal",
        "prepare",
        "--goal-id",
        "r9",
        "--requirement",
        "S1",
        "--artifact",
        "scripts/check.sh",
        "--check-command",
        "sh scripts/check.sh",
        "--config",
        config.to_str().unwrap(),
    ]
    .map(str::to_owned)
    .to_vec();
    let before = project.native_store_snapshot();
    let prepared = exact_value(&project, &prepare);
    assert_eq!(project.native_store_snapshot(), before);
    assert_eq!(prepared["expectedGoalEventSha256"], recorded["eventSha256"]);
    assert!(
        serde_json::to_vec(&prepared["beginRoute"]["command"])
            .unwrap()
            .len()
            <= 1024
    );
    let begin = filled_begin(&prepared["beginRoute"], &prepare);
    assert_eq!(option(&begin, "--goal"), None);
    let marker = begin
        .iter()
        .position(|word| word == "--goal-preparation")
        .unwrap();

    let mut no_binding = begin.clone();
    no_binding.drain(marker..=marker + 1);
    refuse_without_writes(&project, &no_binding, "work begin requires --goal GOAL");
    let mut no_value = begin.clone();
    no_value.remove(marker + 1);
    refuse_without_writes(&project, &no_value, "requires a value");
    let mut side_effect = begin.clone();
    side_effect.extend(["--pre-return-command".into(), "sh scripts/check.sh".into()]);
    refuse_without_writes(&project, &side_effect, "is not supported by");

    let original_session = project.native_session.take();
    refuse_without_writes(
        &project,
        &begin,
        "requires its original native conversation",
    );
    project.set_native_session("prepared-different-context");
    let alternate = register(
        &project,
        "Other Goal",
        "other-card.md",
        "Different obligation with the same ID.",
    );
    assert_ne!(alternate["eventSha256"], recorded["eventSha256"]);
    refuse_without_writes(&project, &begin, "Goal preparation changed");
    project.native_session = original_session;

    project.value(
        &[
            "goal",
            "incorporate",
            "--goal-id",
            "r9",
            &format!("--goal={owner_goal}"),
            "--obligation",
            "Additional evidence leaves the named requirement unchanged.",
        ],
        None,
    );
    refuse_without_writes(&project, &begin, "Goal preparation changed");

    // A checker command is a caller-supplied input. A full route carries
    // that argument intact when it alone exceeds the compact preference.
    let check = format!("sh scripts/check.sh {}", "y".repeat(1100));
    let mut long_prepare = prepare;
    let checker = long_prepare
        .iter()
        .position(|word| word == "--check-command")
        .unwrap();
    long_prepare[checker + 1] = check.clone();
    let prepared = exact_value(&project, &long_prepare);
    assert!(prepared["beginRoute"]["argumentBudgetExceeded"].is_string());
    assert_eq!(prepared["beginRoute"]["sameConfigRequired"], false);
    assert_eq!(prepared["beginRoute"]["sameExecutableRequired"], false);
    let fresh = filled_begin(&prepared["beginRoute"], &long_prepare);
    let started = exact_value(&project, &fresh);
    let work = started["work"].as_str().unwrap();
    let token = work.strip_prefix("smw_").unwrap();
    let ledger = fs::read_to_string(
        project
            .root
            .join(format!(".exitbind/runs/work-{token}.jsonl")),
    )
    .unwrap();
    let start: Value = serde_json::from_str(ledger.lines().next().unwrap()).unwrap();
    assert_eq!(start["goal"], owner_goal);
    assert_eq!(start["checkPolicy"]["command"], check);
    assert_eq!(start["reviewPolicy"]["decision"], "required");
    assert_eq!(
        row(&project.status(), "S1")["support"][0]["mapping"]["work"],
        work
    );
    refuse_without_writes(&project, &fresh, "Goal preparation changed");
}

#[test]
fn partially_recorded_project_preparation_cannot_start_a_second_work() {
    use sha2::{Digest, Sha256};

    let (project, _outside, check) = fresh("prepared-project-partial-start", None);
    let report = setup(&project, &check, true);
    let commands = printed(&report);
    exact_value(&project, &commands[0]);
    let prepare = &commands[1];
    let prepared = exact_value(&project, prepare);
    let begin = filled_begin(&prepared["beginRoute"], prepare);
    let binding = option(&begin, "--goal-preparation").unwrap();
    let token = format!(
        "{:x}",
        Sha256::digest(format!("exitbind.prepared-project-work.v1\n{binding}"))
    );
    let runs = project.root.join(".exitbind/runs");
    fs::write(
        runs.join(format!("work-{token}.named-goal-scope.json")),
        "Occupied fixture path represents a post-start companion write failure.",
    )
    .unwrap();
    let goal = project.goal_journal().unwrap();
    let partial = project.call_exact_argv(&begin);
    assert!(!partial.status.success(), "{partial:?}");
    let work = format!("smw_{token}");
    assert!(
        String::from_utf8_lossy(&partial.stdout).contains(&work)
            || String::from_utf8_lossy(&partial.stderr).contains(&work),
        "{partial:?}"
    );
    assert!(runs.join(format!("work-{token}.jsonl")).is_file());
    assert_eq!(project.goal_journal().unwrap(), goal);
    refuse_without_writes(&project, &begin, "already has a ledger");

    let alternate_review = begin
        .into_iter()
        .map(|word| {
            if word == "required" {
                "omitted".to_owned()
            } else {
                word
            }
        })
        .collect::<Vec<_>>();
    refuse_without_writes(&project, &alternate_review, "already has a ledger");
    assert_eq!(
        project
            .run_entries()
            .iter()
            .filter(|path| path.ends_with(".jsonl"))
            .count(),
        1
    );
}

#[test]
fn prepared_begin_keeps_option_like_values_as_single_arguments() {
    let project = Project::new("goal-preparation-option-values");
    project.file("card.md", "Check the exact source.\n");
    project.file("--check.sh", "test -s card.md\n");
    project.value(
        &[
            "goal",
            "incorporate",
            "--goal-id=--round",
            "--goal",
            "Check source",
            "--project",
        ],
        None,
    );
    project.value(
        &[
            "goal",
            "require",
            "--goal-id=--round",
            "--requirement=--row",
            "--obligation",
            "Check the exact source.",
            "--artifact",
            "card.md",
            "--project",
        ],
        None,
    );
    project.value(&["goal", "cover", "--goal-id=--round", "--project"], None);
    let config = project.root.join("exitbind.json");
    let prepare = [
        env!("CARGO_BIN_EXE_exitbind"),
        "goal",
        "prepare",
        "--goal-id=--round",
        "--requirement=--row",
        "--artifact=--check.sh",
        "--check-command",
        "sh ./--check.sh",
        "--project",
        "--config",
        config.to_str().unwrap(),
    ]
    .map(str::to_owned)
    .to_vec();
    let prepared = exact_value(&project, &prepare);
    let begin = filled_begin(&prepared["beginRoute"], &prepare);
    for word in [
        "--goal-id=--round",
        "--requirement=--row",
        "--artifact=--check.sh",
    ] {
        assert!(begin.iter().any(|argument| argument == word), "{begin:?}");
    }
    let started = exact_value(&project, &begin);
    let status = project.value(&["goal", "status", "--project", "--json"], None);
    assert_eq!(
        row(&status, "--row")["support"][0]["mapping"]["work"],
        started["work"]
    );
}

#[test]
fn prepared_native_work_with_missing_companions_cannot_map_to_a_project_goal() {
    let (mut project, _outside, check) = fresh("prepared-native-scope-recovery", None);
    let project_commands = printed(&setup(&project, &check, true));
    let project_cover = exact_value(&project, &project_commands[0]);
    project.set_native_session("prepared-native-scope-recovery-owner");
    let native_commands = printed(&setup(&project, &check, true));
    let native_cover = exact_value(&project, &native_commands[0]);
    assert_eq!(native_cover["requirements"], project_cover["requirements"]);
    let prepare = &native_commands[1];
    let prepared = exact_value(&project, prepare);
    let started = exact_value(&project, &filled_begin(&prepared["beginRoute"], prepare));
    let work = started["work"].as_str().unwrap();
    let token = work.strip_prefix("smw_").unwrap();
    let runs = project.root.join(".exitbind/runs");
    let ledger = fs::read_to_string(runs.join(format!("work-{token}.jsonl"))).unwrap();
    assert!(ledger.contains("preparedNativeScope"));

    // Preserve the immutable start and Goal journal. Missing sidecars model
    // the part of a native start where exact linkage or its scope is absent.
    for suffix in ["named-goal-scope", "session-goal"] {
        let name = format!("work-{token}.{suffix}.json");
        fs::rename(runs.join(&name), project._base.join(name)).unwrap();
    }
    let native = project.native_session.take();
    let config = project.root.join("exitbind.json");
    let assign = [
        env!("CARGO_BIN_EXE_exitbind"),
        "goal",
        "assign",
        "--goal-id",
        "r9",
        "--requirement",
        "S1",
        "--result-ref",
        work,
        "--project",
        "--config",
        config.to_str().unwrap(),
    ]
    .map(str::to_owned)
    .to_vec();
    refuse_without_writes(
        &project,
        &assign,
        "requires its original native Goal journal",
    );

    project.native_session = native;
    let mut native_assign = assign;
    native_assign.retain(|word| word != "--project");
    refuse_without_writes(
        &project,
        &native_assign,
        "needs exact work link-session recovery",
    );
    let linked = project.value(&["work", "link-session", work, "--json"], None);
    assert_eq!(linked["work"], work);
    exact_value(&project, &native_assign);
    let current = project.status();
    assert_eq!(row(&current, "S1")["support"][0]["mapping"]["work"], work);
    let project_current = project.value(&["goal", "status", "--project", "--json"], None);
    assert_eq!(row(&project_current, "S1")["mapped"], false);
}

#[test]
fn native_goal_routes_refuse_identical_events_from_other_journals() {
    let root_name = if cfg!(target_os = "linux") {
        // Escaping pushes the argv above its budget while the real path
        // remains eligible for a native journey start.
        ("\"".repeat(190) + "/").repeat(2) + "project"
    } else {
        "project".to_owned()
    };
    let source = "work/r9/00_TASK.md";
    let (mut project, _outside, check) = fresh_at(
        "native-original-scope",
        Some("native-original-a"),
        &root_name,
        source,
    );
    let goal = "Ship the R9 parser, store and report";
    let mut routes = printed(&setup(&project, &check, true));
    let cover = routes.remove(0);
    let prepare = routes.remove(0);
    let summary = exact_value(&project, &cover);
    let original = restored(&summary["original"], &cover);
    let event = summary["eventSha256"].as_str().unwrap();
    let scope = summary["original"]["expectedScopeSha256"].as_str().unwrap();
    assert_eq!(option(&original, "--expected-sha256"), Some(event));
    assert_eq!(option(&original, "--expected-scope-sha256"), Some(scope));
    assert_eq!(option(&original, "--config"), option(&cover, "--config"));
    if cfg!(target_os = "linux") {
        assert!(option(&cover, "--config").unwrap().len() <= 512);
        assert!(serde_json::to_vec(&original).unwrap().len() > 1024);
        assert_eq!(summary["original"]["sameConfigRequired"], true);
    }
    assert!(
        serde_json::to_vec(&summary["original"]["command"])
            .unwrap()
            .len()
            <= 1024
    );
    let owner = project.native_session.clone().unwrap();
    let root_before = super::setup_first_work::tree(&project.root);
    let native_before = project.native_store_snapshot();
    let prepared = exact_value(&project, &prepare);
    let begin = filled_begin(&prepared["beginRoute"], &prepare);
    let recovered = exact_value(&project, &original);
    assert_source(&recovered, goal, 5, source, CARD);
    assert_eq!(recovered["eventSha256"], event);
    assert_eq!(super::setup_first_work::tree(&project.root), root_before);
    assert_eq!(project.native_store_snapshot(), native_before);

    project.set_native_session("native-original-b");
    let other_cover = printed(&setup(&project, &check, true)).remove(0);
    let other = exact_value(&project, &other_cover);
    assert_eq!(other["eventSha256"], event);
    assert_ne!(other["original"]["expectedScopeSha256"], scope);
    assert_eq!(project.status()["eventSha256"], event);
    refuse_without_writes(
        &project,
        &original,
        "requires the original native Goal journal",
    );
    refuse_without_writes(&project, &begin, "Goal preparation changed");

    // The same host selector can also lead to a different native store.
    project.native_session = Some((owner.0.clone(), project._base.join("another-session-store")));
    let displaced_cover = printed(&setup(&project, &check, true)).remove(0);
    let displaced = exact_value(&project, &displaced_cover);
    assert_eq!(displaced["eventSha256"], event);
    assert_ne!(displaced["original"]["expectedScopeSha256"], scope);
    refuse_without_writes(
        &project,
        &original,
        "requires the original native Goal journal",
    );
    refuse_without_writes(&project, &begin, "Goal preparation changed");

    project.native_session = Some(owner);
    assert_source(&exact_value(&project, &original), goal, 5, source, CARD);
    let started = exact_value(&project, &begin);
    assert_eq!(
        row(&project.status(), "S1")["support"][0]["mapping"]["work"],
        started["work"]
    );
    assert_eq!(
        project
            .run_entries()
            .iter()
            .filter(|path| path.ends_with(".jsonl"))
            .count(),
        1
    );
}
