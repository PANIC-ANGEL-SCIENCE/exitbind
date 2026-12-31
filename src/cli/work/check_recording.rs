// Parses commands for separately owned check recorders.
// Refuses unbound launch requests; see `src/work/check_recording.rs`.
//! Parses Work check planning, detached recording, and read-only lookup.

use super::*;
use crate::work::check_recording;

pub(super) fn add_plan_hint(
    loaded: &config::Loaded,
    view: &mut Value,
    limit: usize,
) -> Result<(), String> {
    if view["effectiveAction"]["exists"] != true || view["effectiveAction"]["kind"] != "check" {
        return Ok(());
    }
    let Some(work) = view["work"].as_str() else {
        return Ok(());
    };
    if let Some(hint) = check_recording::plan_hint(loaded, work) {
        view["checkPlan"] = hint;
        if serde_json::to_vec(view)
            .map_err(|error| error.to_string())?
            .len()
            >= limit
        {
            view.as_object_mut()
                .expect("Work view object")
                .remove("checkPlan");
        }
    }
    Ok(())
}

pub(super) fn command(loaded: &config::Loaded, a: &Arguments, action: &str) -> Result<(), String> {
    let get = |name: &str| a.options.get(name).map(String::as_str);
    if matches!(action, "check-site-identity" | "check-sites") {
        args::assert_options(action, a, &["config", "json"])?;
        args::assert_positionals(action, a, 1)?;
        return print_json(&if action == "check-sites" {
            check_recording::inventory(loaded)?
        } else {
            check_recording::local_identity()?
        });
    }
    use check_recording::delegated;
    if action == "check-execute" {
        args::assert_options(action, a, &["config", "json"])?;
        args::assert_positionals(action, a, 1)?;
        return print_json(&delegated::execute(loaded)?);
    }
    let work = positional(a, 1, "Check recording requires WORK")?;
    let result = match action {
        "check-delegate" => {
            args::assert_options(action, a, &["config", "json", "timeout-ms"])?;
            args::assert_positionals(action, a, 4)?;
            let origin = positional(a, 2, "Delegation requires the original SITE")?;
            let observer = positional(a, 3, "Delegation requires the observing SITE")?;
            delegated::admit(
                loaded,
                work,
                origin,
                observer,
                run::check_observation::timeout(get("timeout-ms"))?,
            )?
        }
        "check-import" => {
            args::assert_options(action, a, &["config", "json"])?;
            args::assert_positionals(action, a, 2)?;
            delegated::import(loaded, work)?
        }
        "check-plan" => {
            args::assert_options(
                action,
                a,
                &["config", "json", "agent", "timeout-ms", "duration-ms"],
            )?;
            args::assert_positionals(action, a, 2)?;
            let agent = get("agent")
                .or_else(|| loaded.lead())
                .ok_or("A configured agent is required")?;
            check_recording::plan(
                loaded,
                work,
                agent,
                run::check_observation::timeout(get("timeout-ms"))?,
                wait_limit(get("duration-ms"))?,
            )?
        }
        "check-status" => {
            args::assert_options(action, a, &["config", "json", "event", "duration-ms"])?;
            args::assert_positionals(action, a, 2)?;
            check_recording::read(
                loaded,
                work,
                get("event"),
                wait_limit(get("duration-ms"))?.unwrap_or(0),
            )?
        }
        "check-start" | "check-record" => {
            args::assert_options(
                action,
                a,
                &["config", "json", "current-binding", "timeout-ms"],
            )?;
            args::assert_positionals(action, a, 3)?;
            let site = positional(a, 2, "Check recording requires a selected SITE")?;
            let binding =
                get("current-binding").ok_or("A bound check site selection is required")?;
            let timeout = run::check_observation::timeout(get("timeout-ms"))?;
            if action == "check-record" {
                return check_recording::record(loaded, work, site, binding, timeout);
            }
            check_recording::start(loaded, work, site, binding, timeout)?
        }
        _ => return Err("Unknown check recording action".into()),
    };
    render(a, &result)
}

fn wait_limit(raw: Option<&str>) -> Result<Option<u64>, String> {
    raw.map(|value| {
        value
            .parse::<u64>()
            .ok()
            .filter(|value| *value <= 60_000)
            .ok_or_else(|| "--duration-ms requires an integer from 0 to 60000".to_owned())
    })
    .transpose()
}

fn render(a: &Arguments, result: &Value) -> Result<(), String> {
    if a.flags.contains_key("json") || result.get("hostSha256").is_some() {
        return print_json(result);
    }
    if let Some(choices) = result["sites"].as_array() {
        if choices.is_empty() {
            println!("No registered site matches this project, caller and check.");
        }
        for choice in choices {
            println!(
                "{} {}: {}",
                choice["site"].as_str().unwrap_or_default(),
                choice["label"].as_str().unwrap_or_default(),
                choice["state"].as_str().unwrap_or_default()
            );
            if let Some(argv) = choice["launch"].as_array() {
                print_command(argv);
            }
        }
        if let Some(reason) = result["localLaunchBlocker"].as_str() {
            println!("{reason}");
        }
    } else {
        println!("{}", result["state"].as_str().unwrap_or_default());
        if let Some(verdict) = result.get("verdict") {
            println!("Recorded verdict {verdict}");
        }
        if let Some(meaning) = result["meaning"].as_str() {
            println!("{meaning}");
        }
    }
    if let Some(meaning) = result["nextAction"]["meaning"].as_str() {
        println!("{meaning}");
    }
    let next = &result["nextAction"];
    if next["sameConfigRequired"] != true && next["sameExecutableRequired"] != true {
        if let Some(argv) = next["command"].as_array() {
            print_command(argv);
        }
    }
    Ok(())
}

fn print_command(argv: &[Value]) {
    let words: Option<Vec<String>> = argv
        .iter()
        .map(|word| word.as_str().map(str::to_owned))
        .collect();
    if let Some(words) = words {
        if let Ok(route) = crate::emitted::Route::printed(&words) {
            println!("{}", route.shell_text());
        }
    }
}
