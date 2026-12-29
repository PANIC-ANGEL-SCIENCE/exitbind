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
    for choice in &mut choices {
        if choice["state"] == "eligible_local" && loaded.lead() == Some(agent) {
            if let Ok(context) = supported_context() {
                let site = choice["site"].as_str().ok_or("site has no identity")?;
                let binding =
                    pending.binding(loaded, work, site, &registry.digest, &context, timeout);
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
        "clientWaitMs":wait, "sites":choices,
        "nextAction": {
            "command":detail.argv_value(),
            "sameConfigRequired":detail.needs_config(),
            "sameExecutableRequired":detail.needs_executable(),
            "meaning":"Use a current local launch if offered. For an eligible handoff, use the already authorized site before starting Work there. Otherwise ask the project owner to verify or update the registry, or inspect the ordinary check."
        },
    }))
}

struct Pending {
    head: String,
    inputs: String,
    target: String,
    command: String,
    requirement: Option<String>,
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
            "domain":"work_check_site_selection_v1", "work":work,
            "configurationSha256":hash::text(&loaded.source), "head":self.head,
            "target":self.target, "inputs":self.inputs, "checkCommandSha256":self.command,
            "requirement":self.requirement, "registrySha256":registry, "site":site,
            "context":context, "timeoutMs":timeout, "producer":crate::producer::observation()
        }))
    }
}
