// Starts and fences the detached Linux recorder.
// Refuses a new effect for a different selection; see `src/run/observed_check.rs`.
//! Starts a Linux recorder in a separate session and admits one exact check.
//! It neither restarts an admitted execution nor chooses a later check.

use super::{launch_context, resolve, sites, Loaded, Pending};
use crate::run::{self, CheckFence};
use serde_json::{json, Value};

struct Selection {
    ledger: String,
    pending: Pending,
    registry: sites::Inventory,
    context: Value,
}

fn selector(
    loaded: &Loaded,
    work: &str,
    site: &str,
    binding: &str,
    timeout: u64,
) -> Result<Selection, String> {
    let ledger = resolve(loaded, work)?;
    let pending = Pending::load(loaded, &ledger)?;
    let context = launch_context(loaded, work, pending.plain_start)?;
    let registry = sites::Inventory::read(loaded)?;
    if pending.binding(loaded, work, site, &registry.digest, &context, timeout) != binding {
        return Err(selection_mismatch(loaded, work, timeout));
    }
    authorize(loaded, &registry, &pending, site, timeout)?;
    Ok(Selection {
        ledger,
        pending,
        registry,
        context,
    })
}

fn selection_mismatch(loaded: &Loaded, work: &str, timeout: u64) -> String {
    let timeout = timeout.to_string();
    let route = crate::emitted::Route::new([
        "work",
        "check-plan",
        work,
        "--timeout-ms",
        &timeout,
        "--json",
    ])
    .config(&loaded.path)
    .within(4096);
    super::super::diagnostic_error(
        "The earlier check selection cannot be used at this Work revision.",
        "check_selection_mismatch",
        "no-change",
        json!({"work":work}),
        json!({
            "command":route.argv_value(),
            "sameConfigRequired":route.needs_config(),
            "sameExecutableRequired":route.needs_executable(),
            "readOnly":true
        }),
    )
}

fn authorize(
    loaded: &Loaded,
    registry: &sites::Inventory,
    pending: &Pending,
    site: &str,
    timeout: u64,
) -> Result<(), String> {
    let lead = loaded
        .lead()
        .ok_or("A configured Lead must select the check site")?;
    if !registry
        .select(loaded, lead, &pending.command, timeout, sites::now()?)?
        .iter()
        .any(|entry| entry["site"] == site && entry["state"] == "eligible_local")
    {
        return Err(
            "The selected site cannot start this check locally; use a fresh check plan".into(),
        );
    }
    Ok(())
}

pub(crate) fn record(
    loaded: &Loaded,
    work: &str,
    site: &str,
    binding: &str,
    timeout: u64,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if unsafe { libc::getsid(0) } != std::process::id() as i32 {
        return Err("Use the selected work check-start route to start a recorder session".into());
    }
    let Selection {
        ledger,
        pending,
        registry,
        context,
    } = selector(loaded, work, site, binding, timeout)?;
    let current_registry = || {
        if launch_context(loaded, work, pending.plain_start)? != context {
            return Err(selection_mismatch(loaded, work, timeout));
        }
        let fresh = sites::Inventory::read(loaded)?;
        if fresh.digest != registry.digest {
            return Err(
                "Check site registry revision differs; inspect the current check status".to_owned(),
            );
        }
        Ok(fresh)
    };
    let fence = CheckFence {
        head: &pending.head,
        inputs: &pending.inputs,
        authorize: &|| authorize(loaded, &current_registry()?, &pending, site, timeout),
        still_valid: &|| current_registry().map(|_| ()),
        mismatch: &|| selection_mismatch(loaded, work, timeout),
    };
    run::observe_check_fenced(
        loaded,
        &ledger,
        &pending.target,
        pending.requirement.as_deref(),
        timeout,
        fence,
    )?;
    Ok(())
}

pub(crate) fn start(
    loaded: &Loaded,
    work: &str,
    site: &str,
    binding: &str,
    timeout: u64,
) -> Result<Value, String> {
    let selection = selector(loaded, work, site, binding, timeout)?;
    let read = super::status::route(loaded, work, None);
    // Resolve everything fallible before spawn where possible. The child can
    // still refuse the exact selection if state or authorization moves.
    let config = loaded
        .path
        .to_str()
        .ok_or("Configuration path is not UTF-8")?;
    if launch_context(loaded, work, selection.pending.plain_start)? != selection.context {
        return Err(selection_mismatch(loaded, work, timeout));
    }
    spawn(config, work, site, binding, timeout)?;
    Ok(json!({
        "work":work, "site":site,
        "state":"recorder_started", "admissionConfirmed":false,
        "nextAction":{"command":read.argv_value(),
            "sameConfigRequired":read.needs_config(), "sameExecutableRequired":read.needs_executable(),
            "meaning":"Read the Work's observation. A missing reply does not establish that execution ended."},
    }))
}

#[cfg(target_os = "linux")]
fn spawn(config: &str, work: &str, site: &str, binding: &str, timeout: u64) -> Result<(), String> {
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
    };
    let executable = crate::emitted::canonical_executable()?;
    let mut command = Command::new(executable);
    command
        .args([
            "work",
            "check-record",
            work,
            site,
            "--current-binding",
            binding,
            "--timeout-ms",
            &timeout.to_string(),
            "--config",
            config,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // The child performs one async-signal-safe syscall between fork and exec.
    // The checker retains its existing, separate process supervision.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let _recorder = command
        .spawn()
        .map_err(|error| format!("Cannot start check recorder: {error}"))?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn spawn(_: &str, _: &str, _: &str, _: &str, _: u64) -> Result<(), String> {
    Err("Use the ordinary check on this host; detached recording is available on Linux".into())
}
