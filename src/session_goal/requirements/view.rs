// Projects current requirement evidence and next routes.
// Refuses named Goals from another project; see `src/session_goal/requirements.rs`.
//! Read-only current requirement-to-evidence projection and useful next routes.

use super::*;

use crate::emitted::Route;

fn route(loaded: &Loaded, route: Route) -> Value {
    crate::work::compact::continuation_route(&loaded.path, route)
}

/// Keep an exact configuration word whenever it fits. When the caller allowed
/// discovery, a bounded route can keep using that discovery context. It must
/// never ask the caller to restore an explicit argument it did not supply.
pub(crate) fn bounded_goal_route(
    loaded: &Loaded,
    route: &Route,
    explicit_config: bool,
) -> Option<Value> {
    let budget = crate::work::compact::CONTINUATION_ARGV_BYTES;
    let configured = route.clone().config(&loaded.path).within_limit(budget);
    if explicit_config
        || configured
            .as_ref()
            .is_some_and(|route| !route.needs_config())
    {
        return configured.map(|route| route.command_json());
    }
    route.within_limit(budget).map(|route| {
        let mut value = route.command_json();
        value["sameConfigDiscoveryRequired"] = json!(true);
        value
    })
}

/// Bind original recovery to both the native journal and its actual store.
/// A different store can contain the same event and the same owner identity.
pub(crate) fn original_native_scope_digest(
    scope: &super::super::native::Scope,
) -> Result<String, String> {
    let journal = work::native_scope_digest(scope)?;
    let root = scope
        .root
        .canonicalize()
        .map_err(|error| format!("Goal journal scope is unavailable: {error}"))?;
    let root = root
        .to_str()
        .ok_or("Goal journal scope is not valid UTF-8")?;
    Ok(hash::value(&json!({
        "kind":"exitbind.goal-original-native-scope.v1",
        "journal":journal,
        "root":root,
    })))
}

/// A prepared-action response; the sealed record and its source stay intact.
pub(crate) fn cover_summary(
    loaded: &Loaded,
    record: &Value,
    scope: &super::super::native::Scope,
    explicit_config: bool,
) -> Result<Value, String> {
    let goal = Goal::read(record)?;
    if effective_identity(loaded, record, &goal)? != identity(loaded)? {
        return Err("named goal belongs to another project".into());
    }
    let event = record["eventSha256"]
        .as_str()
        .ok_or("goal event identity unavailable")?;
    let mut original = Route::new(["goal", "status", "--json", "--expected-sha256", event]);
    let native = if scope.is_session() {
        let binding = original_native_scope_digest(scope)?;
        original = original.words(["--expected-scope-sha256", binding.as_str()]);
        Some(binding)
    } else {
        original = original.words(["--project"]);
        None
    };
    let mut original = bounded_goal_route(loaded, &original, explicit_config)
        .ok_or("the exact Goal recovery route exceeds the argument budget")?;
    original["readOnly"] = json!(true);
    original["expectedEventSha256"] = json!(event);
    original["meaning"] = if let Some(binding) = native {
        original["expectedScopeSha256"] = json!(binding);
        json!("complete current Goal record; a changed event or native journal is refused")
    } else {
        json!("complete current Goal record; a changed event is refused")
    };
    let mut summary = json!({"kind":"goal_coverage_summary", "goalId":record["goalId"],
        "eventSha256":event, "coverageConfirmed":goal.source.coverage_confirmed,
        "requirementCount":goal.requirements.len(),"omittedRequirements":goal.requirements.len(),
        "requirements":[], "original":original});
    for (index, item) in goal.requirements.iter().enumerate() {
        summary["requirements"]
            .as_array_mut()
            .expect("requirements array")
            .push(json!({
            "id":item.id, "revision":item.revision,"text":item.text,
            "source":{"ref":item.source.reference,"sha256":item.source.sha256}}));
        summary["omittedRequirements"] = json!(goal.requirements.len() - index - 1);
        if !crate::presentation::json_output::fits(
            &summary,
            crate::work::compact::MAX_RESPONSE_BYTES,
        )? {
            summary["requirements"]
                .as_array_mut()
                .expect("requirements array")
                .pop();
            summary["omittedRequirements"] = json!(goal.requirements.len() - index);
            break;
        }
    }
    if !crate::presentation::json_output::fits(&summary, crate::work::compact::MAX_RESPONSE_BYTES)?
    {
        return Err("goal coverage summary exceeds the existing response budget".into());
    }
    Ok(summary)
}

fn begin_route(
    loaded: &Loaded,
    record: &Value,
    ids: &str,
    goal: &str,
    integration: bool,
    project_selected: bool,
) -> Value {
    let mut args = Route::new([
        "work",
        "begin",
        "change",
        "--goal",
        goal,
        "--goal-id",
        record["goalId"].as_str().unwrap_or_default(),
        "--requirement",
        ids,
        "--artifact",
        crate::emitted::slot("PROJECT_CHECKER").as_str(),
        "--check-command",
        crate::emitted::slot("CHECK_COMMAND").as_str(),
        "--review-policy",
        crate::emitted::slot("REVIEW_DECISION").as_str(),
    ]);
    if project_selected {
        args = args.words(["--project-goal"]);
    }
    if integration {
        args = args.words(["--scope", "integration"]);
    }
    let mut result = route(loaded, args);
    result["placeholders"] = json!({"PROJECT_CHECKER":"a non-ignored project checker file included in tested inputs",
        "CHECK_COMMAND":"the actual check command naming that checker","REVIEW_DECISION":"the owner's required/omitted choice within this scope"});
    result["effect"] = json!("records a new legitimate Work when executed; no old grant is copied");
    result["afterCurrentAcceptance"] = assignment_route(loaded, record, ids, project_selected);
    result
}

fn assignment_route(loaded: &Loaded, record: &Value, ids: &str, project_selected: bool) -> Value {
    let mut assignment = Route::new([
        "goal",
        "assign",
        "--goal-id",
        record["goalId"].as_str().unwrap_or_default(),
        "--requirement",
        ids,
        "--result-ref",
        crate::emitted::slot("NEW_ACCEPTED_WORK").as_str(),
        "--disposition",
        "replace",
    ]);
    if project_selected {
        assignment = assignment.words(["--project"]);
    }
    route(loaded, assignment)
}

pub(crate) fn projection(loaded: &Loaded, record: &Value) -> Result<Value, String> {
    projection_selected(loaded, &loaded.state_root, false, record)
}

pub(crate) fn projection_selected(
    loaded: &Loaded,
    root: &Path,
    project_selected: bool,
    record: &Value,
) -> Result<Value, String> {
    let goal = Goal::read(record)?;
    let project_identity =
        super::super::owner_correction::recorded_identity(record, &goal.project_identity)?;
    if project_identity != identity(loaded)? {
        return Err("named goal belongs to another project".into());
    }
    let source_error = effective_identity(loaded, record, &goal).err();
    let mut rows = Vec::new();
    let mut evidence = std::collections::BTreeMap::<String, Value>::new();
    for requirement in &goal.requirements {
        let wanted = requirement.reference();
        let mappings = goal
            .mappings
            .iter()
            .filter(|mapping| mapping.active && mapping.requirement.id == requirement.id)
            .collect::<Vec<_>>();
        let mut supports = Vec::new();
        for mapping in &mappings {
            let mut item = json!({"mapping":mapping,"state":"unknown"});
            if mapping.requirement != wanted {
                item["state"] = json!("stale");
                item["reason"] = json!("requirement_revision_changed");
            } else {
                let observed = (|| {
                    if super::super::owner_correction::uncredited_reference(
                        loaded,
                        record,
                        &mapping.work,
                    )? {
                        return Err(
                            "owner correction retained this Work without evidence credit"
                                .to_owned(),
                        );
                    }
                    let ledger = crate::work::resolve(loaded, &mapping.work)?;
                    let (_, events, _) = crate::run::ledger::load(loaded, &ledger)?;
                    if events.first().map_or(true, |start| {
                        start["eventSha256"] != mapping.start_event_sha256
                    }) {
                        return Err("mapped Work start identity changed".to_owned());
                    }
                    let contract = work::contract(loaded, &mapping.work)?;
                    if contract.goal_id != record["goalId"]
                        || contract.project_identity != project_identity
                        || !contract.covers(&wanted)
                    {
                        return Err("mapped Work does not cover the current requirement".to_owned());
                    }
                    match evidence.get(&mapping.work) {
                        Some(cached) => Ok(cached.clone()),
                        None => work::evidence(loaded, &mapping.work, &contract),
                    }
                })();
                let observed = observed.unwrap_or_else(
                    |error| json!({"work":mapping.work,"state":"unknown","reason":error}),
                );
                item["state"] = observed["state"].clone();
                item["evidence"] = observed.clone();
                evidence.insert(mapping.work.clone(), observed);
            }
            supports.push(item);
        }
        let state = if source_error.is_some() {
            "unknown"
        } else if mappings.is_empty() {
            "unmapped"
        } else if supports.iter().any(|item| item["state"] == "failed") {
            "failed"
        } else if supports.iter().any(|item| item["state"] == "stale") {
            "stale"
        } else if supports.iter().any(|item| item["state"] == "unknown") {
            "unknown"
        } else if supports.iter().any(|item| item["state"] == "pending") {
            "pending"
        } else {
            "current"
        };
        let action = if source_error.is_some() {
            Value::Null
        } else if state == "pending" {
            mappings
                .iter()
                .find(|mapping| {
                    supports.iter().any(|item| {
                        item["mapping"]["work"] == mapping.work && item["state"] == "pending"
                    })
                })
                .map(|mapping| {
                    route(
                        loaded,
                        Route::new(["work", "detail", mapping.work.as_str(), "--json"]),
                    )
                })
                .unwrap_or(Value::Null)
        } else if state != "current" {
            begin_route(
                loaded,
                record,
                &requirement.id,
                &format!("Validate or repair: {}", requirement.text),
                false,
                project_selected,
            )
        } else {
            Value::Null
        };
        rows.push(json!({"id":requirement.id,"revision":requirement.revision,"text":requirement.text,
            "source":{"ref":requirement.source.reference,"sha256":requirement.source.sha256},
            "history":requirement.history,"mapped":!mappings.is_empty(),"state":state,"satisfied":state=="current",
            "support":supports,"nextAction":action}));
    }
    let complete =
        goal.source.coverage_confirmed && rows.iter().all(|row| row["satisfied"] == true);
    let corrected =
        !project_selected && super::super::owner_correction::uncredited_binding(record)?.is_some();
    let preparation_ids = if !complete && !corrected {
        rows.iter()
            .find(|row| row["satisfied"] != true)
            .and_then(|row| row["id"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                goal.requirements
                    .iter()
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            })
    } else {
        goal.requirements
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    let preparation = if source_error.is_some() {
        json!({"available":false,"reason":"recorded_source_unavailable"})
    } else if goal.source.coverage_confirmed {
        let mut current = Route::new([
            "goal",
            "prepare",
            "--goal-id",
            record["goalId"].as_str().unwrap_or_default(),
            "--requirement",
            preparation_ids.as_str(),
            "--artifact",
            crate::emitted::slot("PROJECT_CHECKER").as_str(),
            "--check-command",
            crate::emitted::slot("CHECK_COMMAND").as_str(),
            "--json",
        ]);
        if project_selected {
            current = current.words(["--project"]);
        }
        let mut project = current.clone();
        if !project_selected {
            project = project.words(["--project"]);
        }
        if complete {
            current = current.words(["--scope", "integration"]);
            project = project.words(["--scope", "integration"]);
        }
        let current_route = route(loaded, current);
        let project_route = route(loaded, project);
        json!({"available":true,"phase":"before_work_freeze","selectedRequirementIds":preparation_ids.split(',').collect::<Vec<_>>(),
            "scopeRoutes":{"currentGoal":current_route,"projectGoal":project_route},
            "placeholders":{"PROJECT_CHECKER":"current non-ignored project checker file","CHECK_COMMAND":"check command that names PROJECT_CHECKER"},
            "effect":"read-only validation; the returned beginRoute remains a separate Work-creation decision"})
    } else {
        json!({"available":false,"reason":"lead_must_confirm_finite_coverage_first","selectedRequirementIds":preparation_ids.split(',').collect::<Vec<_>>()})
    };
    let category_blocked = |error: &str| {
        error == "additional direct completion is stale or unknown"
            || error.starts_with("additional goal result in ")
            || (corrected && error == "additional goal obligations or decisions remain unresolved")
    };
    let prepare_integration = || {
        let mut current = preparation["scopeRoutes"]["currentGoal"].clone();
        current["placeholders"] = preparation["placeholders"].clone();
        current
    };
    let prepare_validation = || {
        let mut current = preparation["scopeRoutes"]["currentGoal"].clone();
        current["placeholders"] = preparation["placeholders"].clone();
        current["afterCurrentAcceptance"] =
            assignment_route(loaded, record, &preparation_ids, project_selected);
        current
    };
    if corrected && !complete && source_error.is_none() && goal.source.coverage_confirmed {
        let grouped = prepare_validation();
        for row in &mut rows {
            if row["satisfied"] != true && row["state"] != "pending" {
                row["nextAction"] = grouped.clone();
            }
        }
    }
    let next = if source_error.is_some() {
        Value::Null
    } else if !goal.source.coverage_confirmed {
        let mut args = Route::new([
            "goal",
            "cover",
            "--goal-id",
            record["goalId"].as_str().unwrap_or_default(),
            "--view",
            "summary",
        ]);
        if project_selected {
            args = args.words(["--project"]);
        }
        route(loaded, args)
    } else if let Some(row) = rows.iter().find(|row| row["satisfied"] != true) {
        row["nextAction"].clone()
    } else {
        let validate = |work: &str| {
            super::validate_close_candidate(
                loaded,
                root,
                record,
                record["goalId"].as_str().unwrap_or_default(),
                work,
                complete,
            )
        };
        let candidate = if corrected {
            super::super::journey::current_owner_corrected_integrations(loaded, record)?
                .into_iter()
                .find_map(|work| {
                    let validation = validate(&work);
                    (validation.is_ok()
                        || validation
                            .as_ref()
                            .err()
                            .is_some_and(|error| category_blocked(error)))
                    .then_some((work, validation))
                })
        } else {
            goal.mappings
                .iter()
                .filter(|mapping| mapping.active)
                .find_map(|mapping| {
                    let contract = work::contract(loaded, &mapping.work).ok()?;
                    (contract.integration
                        && goal
                            .requirements
                            .iter()
                            .all(|requirement| contract.covers(&requirement.reference()))
                        && evidence
                            .get(&mapping.work)
                            .is_some_and(|result| result["state"] == "current"))
                    .then(|| (mapping.work.clone(), validate(&mapping.work)))
                })
        };
        if let Some((work, validation)) = candidate {
            if validation
                .as_ref()
                .err()
                .is_some_and(|error| category_blocked(error))
            {
                super::super::progress::categories::category_revalidation_route(
                    loaded,
                    record,
                    project_selected,
                )
                .unwrap_or(Value::Null)
            } else if validation.is_ok() {
                let mut args = Route::new([
                    "goal",
                    "close",
                    "--goal-id",
                    record["goalId"].as_str().unwrap_or_default(),
                    "--result-ref",
                    work.as_str(),
                    "--view",
                    "event",
                    "--json",
                ]);
                if project_selected {
                    args = args.words(["--project"]);
                }
                route(loaded, args)
            } else if corrected {
                prepare_integration()
            } else {
                let ids = goal
                    .requirements
                    .iter()
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                begin_route(
                    loaded,
                    record,
                    &ids,
                    "Validate the final integration of every agreed requirement.",
                    true,
                    project_selected,
                )
            }
        } else if corrected {
            prepare_integration()
        } else {
            let ids = goal
                .requirements
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>()
                .join(",");
            begin_route(
                loaded,
                record,
                &ids,
                "Validate the final integration of every agreed requirement.",
                true,
                project_selected,
            )
        }
    };
    let source_status = source_error.map_or_else(
        || json!({"state":"current"}),
        |error| {
            let detail = match crate::drift::split(&error) {
                Some((context, mut value)) => {
                    value["context"] = json!(context);
                    value
                }
                None => json!({"error":error}),
            };
            json!({"state":"unavailable","detail":detail})
        },
    );
    Ok(
        json!({"goalId":record["goalId"],"goalRevision":record["revision"],"source":{"ref":goal.source.reference,"sha256":goal.source.sha256},
        "sourceStatus":source_status,
        "coverageConfirmed":goal.source.coverage_confirmed,"coverageOwner":"lead","coverageLimit":"Declared finite coverage is not proof of complete natural-language interpretation.",
        "requirements":rows,"coverageCurrent":complete,"preFreezePreparation":preparation,"historicalClosure":record["closure"],"nextAction":next,"readOnly":true}),
    )
}

pub(crate) fn all_current(loaded: &Loaded, record: &Value) -> Result<bool, String> {
    Ok(projection(loaded, record)?["coverageCurrent"] == true)
}
