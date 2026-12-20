// Dispatches Goal commands and their bounded read routes.
// Refuses recovery outside the original Goal owner context; see `src/cli/mod.rs`.
//! Canonical goal commands and bounded observational routes.

use super::goal_action::{Admission, GoalAction};
use super::{args, config, option, positional, print_json, status, Arguments};
use serde_json::{json, Value};
use std::io::{IsTerminal, Read};

pub(super) fn command(l: &config::Loaded, a: &Arguments) -> Result<(), String> {
    let action = positional(
        a,
        0,
        "goal requires prepare, incorporate, require, cover, assign, close, recover, correct-owner, adopt, status, or usage",
    )?;
    let action = GoalAction::parse(action).ok_or(
        "goal requires prepare, incorporate, require, cover, assign, close, recover, correct-owner, adopt, status, or usage",
    )?;
    admit_foreign_owner(l, a, action)?;
    match action {
        GoalAction::CorrectOwner => {
            args::assert_options(
                "goal correct-owner",
                a,
                &[
                    "config",
                    "json",
                    "target-config",
                    "relocations",
                    "request-id",
                    "reason",
                    "old-writers-quiesced",
                    "uncredited-members",
                    "source-writers-quiesced",
                    "current-binding",
                    "apply",
                    "abort",
                ],
            )?;
            args::assert_positionals("goal correct-owner", a, 1)?;
            let response = crate::session_goal::owner_correction::correct(
                l,
                crate::session_goal::owner_correction::OwnerCorrectionRequest {
                    target_config: option(
                        a,
                        "target-config",
                        "goal correct-owner requires --target-config PATH",
                    )?,
                    relocations: option(
                        a,
                        "relocations",
                        "goal correct-owner requires --relocations JSON",
                    )?,
                    request_id: option(
                        a,
                        "request-id",
                        "goal correct-owner requires --request-id ID",
                    )?,
                    reason: option(a, "reason", "goal correct-owner requires --reason TEXT")?,
                    old_writers_quiesced: a.flags.contains_key("old-writers-quiesced"),
                    uncredited_members: a.options.get("uncredited-members").map(String::as_str),
                    source_writers_quiesced: a.flags.contains_key("source-writers-quiesced"),
                    current_binding: a.options.get("current-binding").map(String::as_str),
                    apply: a.flags.contains_key("apply"),
                    abort: a.flags.contains_key("abort"),
                },
            )?;
            print_json(&response)
        }
        GoalAction::Quarantine => {
            args::assert_options(
                "goal quarantine",
                a,
                &[
                    "config",
                    "json",
                    "source-config",
                    "verification-work",
                    "request-id",
                    "reason",
                    "apply",
                    "current-binding",
                ],
            )?;
            args::assert_positionals("goal quarantine", a, 2)?;
            let response = crate::session_goal::quarantine::record(
                l,
                crate::session_goal::quarantine::Request {
                    source_config: option(
                        a,
                        "source-config",
                        "goal quarantine requires --source-config PATH",
                    )?,
                    old_work: positional(a, 1, "goal quarantine requires OLD_WORK")?,
                    verification_work: option(
                        a,
                        "verification-work",
                        "goal quarantine requires --verification-work WORK",
                    )?,
                    request_id: option(
                        a,
                        "request-id",
                        "goal quarantine requires --request-id ID",
                    )?,
                    reason: option(a, "reason", "goal quarantine requires --reason TEXT")?,
                    apply: a.flags.contains_key("apply"),
                    current_binding: a.options.get("current-binding").map(String::as_str),
                },
            )?;
            print_json(&response)
        }
        GoalAction::Recover => {
            args::assert_options(
                "goal recover",
                a,
                &[
                    "config",
                    "project",
                    "source-config",
                    "historical-fixtures",
                    "endpoint-configs",
                    "retirements",
                    "source-writers-quiesced",
                    "upsert-group",
                    "request-id",
                    "reason",
                    "current-binding",
                    "apply",
                    "json",
                ],
            )?;
            args::assert_positionals("goal recover", a, 1)?;
            if a.flags.contains_key("project") {
                return Err(
                    "goal recover is available only in the original native Goal owner context"
                        .into(),
                );
            }
            let scope = journal_scope(l, a, false)?;
            scope.require_owner()?;
            crate::session_goal::recovery::recover(
                &scope.root,
                l,
                crate::session_goal::recovery::Request {
                    source_config: option(
                        a,
                        "source-config",
                        "goal recover requires --source-config PATH",
                    )?,
                    historical_fixtures: a
                        .options
                        .get("historical-fixtures")
                        .map(String::as_str)
                        .unwrap_or(""),
                    endpoint_configs: a.options.get("endpoint-configs").map(String::as_str),
                    retirements: a.options.get("retirements").map(String::as_str),
                    source_writers_quiesced: a.flags.contains_key("source-writers-quiesced"),
                    upsert_group: a.flags.contains_key("upsert-group"),
                    request_id: option(a, "request-id", "goal recover requires --request-id ID")?,
                    reason: option(a, "reason", "goal recover requires --reason TEXT")?,
                    apply: a.flags.contains_key("apply"),
                    current_binding: a.options.get("current-binding").map(String::as_str),
                },
            )
            .and_then(|value| print_json(&value))
        }
        GoalAction::Prepare => {
            args::assert_options(
                "goal prepare",
                a,
                &[
                    "config",
                    "project",
                    "goal-id",
                    "requirement",
                    "artifact",
                    "check-command",
                    "scope",
                    "basis",
                    "json",
                ],
            )?;
            args::assert_positionals("goal prepare", a, 1)?;
            let scope = journal_scope(l, a, false)?;
            scope.require_owner_or_project()?;
            let project_selected = !scope.is_session();
            let goal_id = option(a, "goal-id", "goal prepare requires --goal-id ID")?;
            let ids = option(a, "requirement", "goal prepare requires --requirement IDs")?;
            let command = option(
                a,
                "check-command",
                "goal prepare requires --check-command COMMAND",
            )?;
            let derived = crate::session_goal::requirements::resolve_checker(
                l,
                a.options.get("artifact").map(String::as_str),
                command,
            )?;
            let checker = derived.path.as_str();
            if let Some(refusal) =
                crate::project::readiness::checker_refusal(&l.product_root, command)
            {
                return Err(format!(
                    "goal prepare refused before preparing the contract: {refusal}"
                ));
            }
            let readiness = crate::project::commands::readiness_for(l, Some(command));
            let integration = match a.options.get("scope").map(String::as_str) {
                None => false,
                Some("integration") => true,
                Some(_) => return Err("named Work scope must be integration when supplied".into()),
            };
            let prepared = crate::session_goal::requirements::prepare_start(
                crate::session_goal::requirements::PrepareRequest {
                    root: &scope.root,
                    loaded: l,
                    goal_id,
                    ids,
                    checker,
                    command,
                    basis: a.options.get("basis").map(String::as_str),
                    integration,
                    scope: if scope.is_session() {
                        crate::session_goal::requirements::ContractScope::Session
                    } else {
                        crate::session_goal::requirements::ContractScope::Project
                    },
                },
                &scope,
            )?;
            let corrected_integration = prepared.corrected_integration;
            // An integration over the conversation journey freezes its
            // accepted members when that freeze would succeed now; otherwise
            // the route omits the flag and the response says why.
            let journey_omitted = if !integration {
                None
            } else if project_selected {
                Some("the project Goal is selected; journey integration freezes the conversation Goal's members".to_owned())
            } else {
                crate::session_goal::journey::prepare(l, Some(&prepared.basis), checker, command)
                    .err()
                    .map(|error| crate::drift::plain(&error))
            };
            let review = if corrected_integration {
                "required".to_owned()
            } else {
                crate::emitted::slot("REVIEW_DECISION")
            };
            let journey_integration = integration && journey_omitted.is_none();
            let binding = prepared.begin_binding(l, &scope, command, journey_integration)?;
            let mut begin = crate::emitted::Route::new([
                "work",
                "begin",
                "change",
                "--goal-preparation",
                binding.as_str(),
            ])
            .option_value("--goal-id", goal_id)
            .option_value("--requirement", ids)
            .option_value("--artifact", checker)
            .option_value("--check-command", command)
            .words(["--review-policy", review.as_str(), "--detail"]);
            if integration {
                begin = begin.words(["--scope", "integration"]);
                if journey_integration {
                    begin = begin.words(["--journey-integration"]);
                }
            }
            if let Some(basis) = a.options.get("basis") {
                begin = begin.option_value("--basis", basis);
            }
            if project_selected {
                begin = begin.words(["--project-goal"]);
            }
            let route = if corrected_integration && journey_omitted.is_some() {
                Value::Null
            } else {
                match crate::session_goal::requirements::bounded_goal_route(
                    l,
                    &begin,
                    a.options.contains_key("config"),
                ) {
                    Some(route) => route,
                    None => json!({"command":begin.config(&l.path).full_argv()?,
                        "sameExecutableRequired":false,"sameConfigRequired":false,
                        "argumentBudgetExceeded":"required command arguments exceed the compact route budget; this is the full route"}),
                }
            };
            let scope_label = match prepared.scope {
                crate::session_goal::requirements::ContractScope::Project => "project",
                crate::session_goal::requirements::ContractScope::Session => "session",
            };
            print_json(&json!({"kind":"named_coverage_preparation","readOnly":true,
                "goalId":prepared.goal_id,"expectedGoalEventSha256":prepared.event_sha256,
                "selectedRequirementIds":prepared.requirements.split(',').collect::<Vec<_>>(),
                "contractScope":scope_label,"projectIdentitySha256":prepared.project_identity,
                "checker":{"path":checker,"sha256":prepared.checker_sha256,
                    "derived":!a.options.contains_key("artifact"),"via":derived.via},
                "integration":integration,"beginRoute":route,"journeyIntegrationOmitted":journey_omitted,
                "readiness":readiness,
                "placeholders":if corrected_integration { json!({}) } else { json!({"REVIEW_DECISION":"the owner's required or omitted review choice"}) },
                "effect":"no Work is started or frozen until beginRoute is executed"}))
        }
        GoalAction::Require => {
            args::assert_options(
                "goal require",
                a,
                &[
                    "config",
                    "project",
                    "goal-id",
                    "requirement",
                    "obligation",
                    "artifact",
                    "json",
                ],
            )?;
            args::assert_positionals("goal require", a, 1)?;
            let scope = journal_scope(l, a, false)?;
            scope.require_owner_or_project()?;
            print_json(&crate::session_goal::requirements::require(
                &scope.root,
                l,
                option(a, "goal-id", "goal require requires --goal-id ID")?,
                option(a, "requirement", "goal require requires --requirement ID")?,
                option(
                    a,
                    "obligation",
                    "goal require requires --obligation EXACT_TEXT",
                )?,
                option(
                    a,
                    "artifact",
                    "goal require requires --artifact APPROVED_SOURCE_FILE",
                )?,
            )?)
        }
        GoalAction::Cover => {
            args::assert_options(
                "goal cover",
                a,
                &["config", "project", "goal-id", "json", "view"],
            )?;
            args::assert_positionals("goal cover", a, 1)?;
            if a.options.get("view").is_some_and(|view| view != "summary") {
                return Err("goal cover --view accepts only summary".into());
            }
            let scope = journal_scope(l, a, false)?;
            scope.require_owner_or_project()?;
            let record = crate::session_goal::requirements::cover(
                &scope.root,
                l,
                option(a, "goal-id", "goal cover requires --goal-id ID")?,
            )?;
            if a.options.contains_key("view") {
                print_json(&crate::session_goal::requirements::cover_summary(
                    l,
                    &record,
                    !scope.is_session(),
                    a.options.contains_key("config"),
                )?)
            } else {
                print_json(&record)
            }
        }
        GoalAction::Assign => {
            args::assert_options(
                "goal assign",
                a,
                &[
                    "config",
                    "project",
                    "goal-id",
                    "requirement",
                    "result-ref",
                    "disposition",
                    "json",
                ],
            )?;
            args::assert_positionals("goal assign", a, 1)?;
            let scope = journal_scope(l, a, false)?;
            scope.require_owner_or_project()?;
            let disposition = a
                .options
                .get("disposition")
                .map(String::as_str)
                .unwrap_or("add");
            if !matches!(disposition, "add" | "replace") {
                return Err("goal assign disposition must be add or replace".into());
            }
            print_json(&crate::session_goal::requirements::assign(
                &scope.root,
                l,
                option(a, "goal-id", "goal assign requires --goal-id ID")?,
                option(a, "requirement", "goal assign requires --requirement IDs")?,
                option(a, "result-ref", "goal assign requires --result-ref WORK")?,
                disposition == "replace",
            )?)
        }
        GoalAction::Incorporate => {
            args::assert_options(
                "goal incorporate",
                a,
                &[
                    "config",
                    "project",
                    "goal-id",
                    "goal",
                    "obligation",
                    "finding",
                    "blocker",
                    "decision",
                    "external-action",
                    "scope",
                    "disposition",
                    "result-ref",
                    "expected-event-sha256",
                    "consider",
                    "none-applicable",
                    "direct",
                    "external-scope",
                    "json",
                ],
            )?;
            args::assert_positionals("goal incorporate", a, 1)?;
            let scope = journal_scope(l, a, true)?;
            scope.require_owner_or_project()?;
            let goal_id = option(a, "goal-id", "goal incorporate requires --goal-id")?;
            let goal = option(a, "goal", "goal incorporate requires --goal")?;
            let direct = a.flags.contains_key("direct");
            if direct && a.options.contains_key("expected-event-sha256") {
                return Err("--expected-event-sha256 cannot be used with --direct".into());
            }
            let direct_items = [
                ("obligations", a.options.get("obligation")),
                ("findings", a.options.get("finding")),
                ("blockers", a.options.get("blocker")),
                ("decisions", a.options.get("decision")),
                ("externalActions", a.options.get("external-action")),
            ];
            let selected = direct_items
                .iter()
                .filter_map(|(category, value)| value.as_deref().map(|item| (*category, item)))
                .collect::<Vec<_>>();
            let value = if direct && selected.len() == 1 {
                let (category, item) = selected[0];
                crate::session_goal::direct_complete(
                    &scope.root,
                    l,
                    crate::session_goal::DirectCompletionRequest {
                        goal_id,
                        goal,
                        category,
                        item,
                        external_scope: a.options.get("external-scope").map(String::as_str),
                        native_session: scope.is_session(),
                    },
                )?
            } else {
                crate::session_goal::incorporate_with_expected_event(
                    &scope.root,
                    l,
                    goal_id,
                    goal,
                    a.options.get("obligation").map(String::as_str),
                    a.options.get("finding").map(String::as_str),
                    a.options.get("blocker").map(String::as_str),
                    a.options.get("decision").map(String::as_str),
                    a.options.get("external-action").map(String::as_str),
                    a.options.get("scope").map(String::as_str),
                    a.options.get("disposition").map(String::as_str),
                    a.options.get("result-ref").map(String::as_str),
                    a.options.get("consider").map(String::as_str),
                    a.options.get("none-applicable").map(String::as_str),
                    scope.is_session(),
                    a.options.get("expected-event-sha256").map(String::as_str),
                )?
            };
            print_json(&value)
        }
        GoalAction::Close => {
            args::assert_options(
                "goal close",
                a,
                &[
                    "config",
                    "project",
                    "goal-id",
                    "result-ref",
                    "direct",
                    "json",
                    "view",
                ],
            )?;
            args::assert_positionals("goal close", a, 1)?;
            if a.options.get("view").is_some_and(|view| view != "event") {
                return Err("goal close --view accepts only event".into());
            }
            let scope = journal_scope(l, a, false)?;
            scope.require_owner_or_project()?;
            let goal_id = option(a, "goal-id", "goal close requires --goal-id")?;
            let previous = crate::session_goal::read(&scope.root)?;
            let mut value = if a.flags.contains_key("direct") {
                crate::session_goal::close_direct(
                    &scope.root,
                    l,
                    goal_id,
                    a.options.get("result-ref").map(String::as_str),
                )?
            } else {
                crate::session_goal::close(
                    &scope.root,
                    l,
                    goal_id,
                    option(a, "result-ref", "goal close requires --result-ref")?,
                )?
            };
            if a.options.get("view").is_some() {
                let newly_closed = previous.as_ref().map(|record| &record["eventSha256"])
                    != Some(&value["eventSha256"]);
                return print_json(&super::goal_completion::response(
                    l,
                    Some(&value),
                    newly_closed,
                    a.flags.contains_key("project"),
                )?);
            }
            let named = crate::session_goal::requirements::named(&value);
            let native_governed = scope.is_session() && value["closure"]["kind"] != "direct";
            if named || native_governed {
                let rendered = crate::session_goal::presentation_for_selected(
                    l,
                    Some(&value),
                    &scope.root,
                    a.flags.contains_key("project"),
                )?;
                value["presentation"] = json!({"terminal": rendered["terminal"]});
                if !a.flags.contains_key("json") {
                    if let Some(terminal) = rendered["terminal"].as_str() {
                        println!("{terminal}");
                        return Ok(());
                    }
                }
            }
            print_json(&value)
        }
        GoalAction::Usage => {
            args::assert_options(
                "goal usage",
                a,
                &["config", "project", "goal-id", "apply", "json"],
            )?;
            args::assert_positionals("goal usage", a, 1)?;
            let scope = journal_scope(l, a, false)?;
            scope.require_owner_or_project()?;
            let goal_id = option(a, "goal-id", "goal usage requires --goal-id ID")?;
            if goal_id.trim().is_empty() || goal_id.len() > 128 || goal_id.contains('\0') {
                return Err("goal usage requires a non-empty goal identity of at most 128 bytes without NUL".into());
            }
            let value = if a.flags.contains_key("apply") {
                let mut event = numeric_input()?;
                if event.get("goalId").is_some_and(|value| value != goal_id) {
                    return Err("usage observation goal identity does not match --goal-id".into());
                }
                event["goalId"] = json!(goal_id);
                crate::session_goal::usage::record_goal_numeric_event(&scope.root, l, &event)?
            } else {
                crate::session_goal::usage::details_for_goal(&scope.root, l, goal_id)
            };
            print_json(&value)
        }
        GoalAction::Adopt => {
            args::assert_options("goal adopt", a, &["config", "session-key", "json"])?;
            args::assert_positionals("goal adopt", a, 1)?;
            print_json(&crate::session_goal::adoption::adopt(
                l,
                option(a, "session-key", "goal adopt requires --session-key KEY")?,
            )?)
        }
        GoalAction::Status => status::goal_status(l, a),
    }
}

/// Refuse a known foreign owner before dispatch. Unowned sessions are left to
/// the action's existing admission, including the explicit adoption path.
fn admit_foreign_owner(
    loaded: &config::Loaded,
    args: &Arguments,
    action: GoalAction,
) -> Result<(), String> {
    let admission = action.admission();
    let scope = match admission {
        Admission::ProjectOrOwner => journal_scope(loaded, args, false)?,
        // Recover rejects --project itself with its existing diagnostic.
        Admission::Owner if action == GoalAction::Recover && args.flags.contains_key("project") => {
            return Ok(())
        }
        Admission::Owner => crate::session_goal::native::scope(loaded, false)?,
        Admission::Adoption | Admission::OwnerCorrection | Admission::ReadOnly => return Ok(()),
    };
    if scope.owner.is_some() {
        match admission {
            Admission::ProjectOrOwner => scope.require_owner_or_project()?,
            Admission::Owner => scope.require_owner()?,
            Admission::Adoption | Admission::OwnerCorrection | Admission::ReadOnly => {
                unreachable!()
            }
        }
    }
    Ok(())
}

pub(super) fn journal_scope(
    loaded: &config::Loaded,
    args: &Arguments,
    establish_owner: bool,
) -> Result<crate::session_goal::native::Scope, String> {
    if args.flags.contains_key("project") {
        Ok(crate::session_goal::native::project_scope(loaded))
    } else {
        crate::session_goal::native::scope(loaded, establish_owner)
    }
}

/// Numeric observations admit bounded allowlisted metadata in the persistence
/// owner. No prompt, output, transcript or provider call belongs to this route.
pub(super) fn numeric_input() -> Result<Value, String> {
    const MAX_BYTES: u64 = 8192;
    if std::io::stdin().is_terminal() {
        return Err("usage observation requires bounded numeric JSON on stdin".into());
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "usage observation input could not be read")?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
        return Err("usage observation input must contain 1–8192 bytes".into());
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| "usage observation input must be valid JSON")?;
    if !value.is_object() {
        return Err("usage observation input must be an object".into());
    }
    Ok(value)
}
