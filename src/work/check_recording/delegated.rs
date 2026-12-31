// Binds delegated check commands to the registered project scope.
// Requires the existing site inventory; see `src/work/check_recording/sites.rs`.
//! Work facade for one delegated full-check attempt.

use super::{sites::Inventory, Loaded};
use crate::run::remote_check::{self, Authorization, Request};
use serde_json::Value;

pub(crate) fn admit(
    loaded: &Loaded,
    work: &str,
    origin: &str,
    observer: &str,
    timeout: u64,
) -> Result<Value, String> {
    remote_check::admit(
        loaded,
        work,
        origin,
        observer,
        timeout,
        |caller, command, at| {
            let inventory = Inventory::read(loaded)?;
            let (origin, origin_expiry) =
                inventory.delegation(loaded, origin, caller, command, at, Some(timeout))?;
            let (observer, observer_expiry) =
                inventory.delegation(loaded, observer, caller, command, at, Some(timeout))?;
            Ok(Authorization {
                origin,
                observer,
                expires_unix_ms: origin_expiry.min(observer_expiry),
                requirements_sha256: inventory.requirements_sha256(command),
            })
        },
    )
}

pub(crate) fn execute(loaded: &Loaded) -> Result<Value, String> {
    remote_check::execute(loaded, |request, at, launch| {
        authorize(loaded, request, at, launch)
    })
}

pub(crate) fn import(loaded: &Loaded, work: &str) -> Result<Value, String> {
    remote_check::import(loaded, work, |request, at| {
        authorize(loaded, request, at, None)
    })
}

fn authorize(
    loaded: &Loaded,
    request: &Request,
    at: u64,
    launch: Option<u64>,
) -> Result<(), String> {
    let path = loaded
        .path
        .to_str()
        .ok_or("Delegation configuration path is unavailable")?;
    let current = crate::config::load(Some(path))?;
    if current.path != loaded.path
        || current.source != loaded.source
        || current.state_root != loaded.state_root
        || current.product_root != loaded.product_root
        || at >= request.expires_unix_ms
    {
        return Err(refusal(
            loaded,
            None,
            Refusal::Configuration,
            Some(&crate::evidence::hash::text(&loaded.source)),
            Some(&crate::evidence::hash::text(&current.source)),
        ));
    }
    let inventory = Inventory::read(&current)?;
    let requirements = inventory.requirements_sha256(&request.command_sha256);
    if requirements != request.requirements_sha256 {
        return Err(refusal(
            loaded,
            None,
            Refusal::Requirements,
            Some(&request.requirements_sha256),
            Some(&requirements),
        ));
    }
    for endpoint in [&request.origin, &request.observer] {
        let (site, expires) = inventory.delegation(
            &current,
            &endpoint.site,
            &request.caller,
            &request.command_sha256,
            at,
            launch,
        )?;
        if &site != endpoint || expires < request.expires_unix_ms {
            return Err(refusal(
                loaded,
                None,
                Refusal::Registry,
                Some(&endpoint.host_sha256),
                Some(&site.host_sha256),
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Refusal {
    Inputs,
    Checker,
    WorkBinding,
    Configuration,
    Registry,
    Requirements,
    Capture,
}

pub(crate) fn refusal(
    loaded: &Loaded,
    work: Option<&str>,
    reason: Refusal,
    bound: Option<&str>,
    observed: Option<&str>,
) -> String {
    use crate::emitted::Route;
    let (code, error) = match reason {
        Refusal::Inputs => (
            "delegation_inputs_mismatch",
            "The tested inputs do not match the admission. Retain the same attempt.",
        ),
        Refusal::Checker => (
            "delegation_checker_mismatch",
            "The covered checker bytes do not match the admission.",
        ),
        Refusal::WorkBinding => (
            "delegation_work_binding_mismatch",
            "The admission is unavailable for this Work and Goal revision.",
        ),
        Refusal::Configuration => (
            "delegation_configuration_mismatch",
            "The selected configuration cannot authorize this delegation.",
        ),
        Refusal::Registry => (
            "delegation_registry_mismatch",
            "The current registry does not authorize this exact delegation.",
        ),
        Refusal::Requirements => (
            "delegation_requirements_mismatch",
            "The current check requirements do not match this delegation.",
        ),
        Refusal::Capture => (
            "delegation_capture_mismatch",
            "The retained bytes cannot verify this recorder outcome.",
        ),
    };
    let mut next = match work {
        Some(work) => Route::new(["work", "check-status", work, "--json"])
            .config(&loaded.path)
            .within(4096)
            .command_json(),
        None => Route::new(["work", "check-sites", "--json"])
            .config(&loaded.path)
            .within(4096)
            .command_json(),
    };
    next["readOnly"] = serde_json::json!(true);
    super::super::diagnostic_error(
        error,
        code,
        "no-check-credit",
        serde_json::json!({"work":work,"boundSha256":bound,"currentSha256":observed}),
        next,
    )
}
