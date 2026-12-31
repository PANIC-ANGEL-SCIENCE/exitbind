// Plans a recorder on one project-authorized execution site.
// Requires a current check and brokered local scope; see `src/run/observed_check.rs`.
//! Plans detached checks and binds one authorized local recorder to one check.
//! Site selection is a local policy check and confers no machine access.

use super::{current_check_target, resolve, Loaded};
use crate::{
    evidence::hash,
    run::{self, RunSnapshot},
};
use serde_json::{json, Value};

pub(crate) mod delegated;
mod recorder;
mod sites;
mod status;

pub(crate) use recorder::{record, start};
pub(crate) use status::read;

fn supported_context() -> Result<Value, String> {
    let context = run::observer_context::current();
    if context["state"] != "available" {
        return Err("Detached checks need Linux with verifiable process identity; use the ordinary local check or inspect the original execution site".into());
    }
    Ok(context)
}

fn launch_context(loaded: &Loaded, work: &str, plain_start: bool) -> Result<Value, String> {
    use crate::session_goal::{association, native};
    let execution = supported_context()?;
    let session = native::current_with_access(native::Access::ReadExisting)
        .map_err(|_| "A detached launch requires one valid native session identity")?;
    let view = association::context_for_work_readonly(loaded, work);
    let caller = match (session, view.context) {
        (Some(session), association::WorkContext::Owner(_))
            if !session.adopted() && view.owner_root.as_ref() == Some(&session.root) =>
        {
            json!({"kind":"native_owner","host":session.host,"selectorKey":session.selector_key,
                "journalRoot":session.root})
        }
        (None, association::WorkContext::NotRequested) if plain_start => {
            if !committed_no_native_admission(loaded, work)? {
                return Err("A detached local launch needs the Work's committed no-native-admission proof".into());
            }
            json!({"kind":"unassociated_local_operator"})
        }
        _ => return Err("A detached launch requires the Work's verified native Goal owner or an unassociated ordinary Work with no native session".into()),
    };
    Ok(json!({"execution":execution,"caller":caller}))
}

fn committed_no_native_admission(loaded: &Loaded, work: &str) -> Result<bool, String> {
    use crate::project::path::{secure_bytes_observation_single_link_bounded, SecureBytesResult};
    use crate::session_goal::association::read_private_companion;

    // Read the existing committed no-admission protocol. A sealed companion
    // matches the exact Work start. Only its empty commit marker proves that
    // the original no-admission write finished.
    let Some(proof) = read_private_companion(
        loaded,
        work,
        ".no-native-admission.json",
        "Work no-admission companion",
        "work_no_native_admission",
        1,
        &["fact"],
    )
    .map_err(|_| "The Work's no-native-admission proof could not be verified")?
    else {
        return Ok(false);
    };
    if proof["fact"] != "no_native_admission" {
        return Ok(false);
    }
    let ledger = resolve(loaded, work)?;
    let stem = ledger
        .strip_suffix(".jsonl")
        .ok_or("Work ledger has no canonical file suffix")?;
    let marker = format!("{stem}.no-native-admission.commit");
    Ok(matches!(secure_bytes_observation_single_link_bounded(
        &loaded.state_root, &marker, "Work no-admission commit marker", 0,
    ), SecureBytesResult::Bytes(bytes) if bytes.is_empty()))
}

pub(crate) fn plan_hint(loaded: &Loaded, work: &str) -> Option<Value> {
    let ledger = resolve(loaded, work).ok()?;
    let (_, events, _) = run::ledger::load(loaded, &ledger).ok()?;
    let start = events.first()?;
    if start["checkObservationProtocol"] != run::check_observation::PROTOCOL {
        return None;
    }
    launch_context(loaded, work, plain_work_start(start)).ok()?;
    let route = crate::emitted::Route::new(["work", "check-plan", work, "--json"])
        .config(&loaded.path)
        .within(1024);
    if route.needs_config() || route.needs_executable() || !route.argv_value().is_array() {
        return None;
    }
    let mut hint = route.command_json();
    hint["readOnly"] = json!(true);
    hint["meaning"] = json!("Plan a detached local check without starting it.");
    Some(hint)
}

pub(crate) fn inventory(loaded: &Loaded) -> Result<Value, String> {
    Ok(sites::Inventory::read(loaded)?.registered())
}

pub(crate) fn local_identity() -> Result<Value, String> {
    let context = supported_context()?;
    Ok(json!({
        "hostSha256":context["hostSha256"], "os":std::env::consts::OS, "arch":std::env::consts::ARCH,
        "visibility":"private registry input"
    }))
}

pub(crate) fn plan(
    loaded: &Loaded,
    work: &str,
    agent: &str,
    timeout: u64,
    wait: Option<u64>,
) -> Result<Value, String> {
    let ledger = resolve(loaded, work)?;
    let pending = Pending::load(loaded, &ledger)?;
    let at = sites::now()?;
    let registry = sites::Inventory::read(loaded)?;
    let mut choices = registry.select(loaded, agent, &pending.command, timeout, at)?;
    let launch = if loaded.lead() == Some(agent) {
        launch_context(loaded, work, pending.plain_start)
    } else {
        Err("This agent view is for planning only".into())
    };
    for choice in &mut choices {
        if choice["state"] == "eligible_local" {
            if let Ok(context) = &launch {
                let site = choice["site"].as_str().ok_or("site has no identity")?;
                let binding =
                    pending.binding(loaded, work, site, &registry.digest, context, timeout);
                let action = crate::emitted::Route::new([
                    "work",
                    "check-start",
                    work,
                    site,
                    "--current-binding",
                    binding.as_str(),
                    "--timeout-ms",
                    timeout.to_string().as_str(),
                    "--json",
                ])
                .config(&loaded.path)
                .within(4096);
                if !action.needs_config() && !action.needs_executable() {
                    choice["launch"] = action.argv_value().clone();
                }
            }
        }
        if let Some(wait) = wait {
            choice["expectedPastClientWait"] = choice["expectedMs"]
                .as_u64()
                .map_or(Value::Null, |duration| json!(duration > wait));
        }
    }
    let detail = crate::emitted::Route::new(["work", "detail", work, "--view", "action", "--json"])
        .config(&loaded.path)
        .within(4096);
    Ok(json!({
        "work":work, "agent":agent, "checkCommandSha256":pending.command,
        "requirementId":pending.requirement, "checkedUnixMs":at, "timeoutMs":timeout,
        "clientWaitMs":wait, "sites":choices, "localLaunchBlocker":launch.err(),
        "nextAction": {
            "command":detail.argv_value(),
            "sameConfigRequired":detail.needs_config(),
            "sameExecutableRequired":detail.needs_executable(),
            "meaning":"Use a current local launch if offered. For an eligible handoff, use the already authorized site before starting Work there. Otherwise ask the project owner to verify or update the registry, or inspect the ordinary check."
        },
    }))
}

fn plain_work_start(start: &Value) -> bool {
    start["action"] == "start"
        && start["supersedes"].is_null()
        && start["basis"].is_null()
        && start.get("quarantineVerification").is_none()
        && start.get("checkReplacement").is_none()
}

struct Pending {
    head: String,
    inputs: String,
    target: String,
    command: String,
    requirement: Option<String>,
    plain_start: bool,
}

impl Pending {
    fn load(loaded: &Loaded, ledger: &str) -> Result<Self, String> {
        let snapshot = RunSnapshot::capture(loaded, ledger)?;
        let state = snapshot.state();
        if state["checkObservationProtocol"] != run::check_observation::PROTOCOL {
            return Err("This historical Work uses the ordinary check route".into());
        }
        let target = current_check_target(&snapshot)?
            .ok_or("No new check is pending; inspect the existing observation or Work decision")?;
        let head = snapshot
            .events()
            .last()
            .and_then(|event| event["eventSha256"].as_str())
            .ok_or("Work has no observed ledger head")?
            .to_owned();
        let inputs = state["inputsSha256"]
            .as_str()
            .ok_or("Current checked inputs could not be established")?
            .to_owned();
        let policy = run::active_check_policy(state, target.requirement_id.as_deref())?;
        run::check_observation::assert_current(loaded, state)?;
        Ok(Self {
            head,
            inputs,
            command: policy.command_sha256,
            target: target.target_event_sha256,
            requirement: target.requirement_id,
            plain_start: snapshot.events().first().is_some_and(plain_work_start),
        })
    }

    fn binding(
        &self,
        loaded: &Loaded,
        work: &str,
        site: &str,
        registry: &str,
        context: &Value,
        timeout: u64,
    ) -> String {
        hash::value(&json!({
            "domain":"work_check_site_selection_v2", "work":work,
            "configurationSha256":hash::text(&loaded.source), "head":self.head,
            "target":self.target, "inputs":self.inputs, "checkCommandSha256":self.command,
            "requirement":self.requirement, "registrySha256":registry, "site":site,
            "context":context, "timeoutMs":timeout, "producer":crate::producer::observation()
        }))
    }
}
