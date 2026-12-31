// Evaluates private owner-declared check sites.
// Grants no host access or check result authority; see `src/work/check_recording.rs`.
//! Evaluates owner-declared project execution sites against one observed check.
//! The registry carries no credentials, network routes or result authority.

use crate::{config::Loaded, evidence::hash, run::observer_context};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path, time::SystemTime};

const MAX_REGISTRY_BYTES: u64 = 65_536;
const MAX_SITES: usize = 32;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Registry {
    version: u32,
    #[serde(default)]
    checks: BTreeMap<String, Needs>,
    sites: Vec<Site>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Needs {
    runtime: Option<String>,
    expected_ms: Option<u64>,
    #[serde(rename = "memoryMiB")]
    memory_mib: Option<u64>,
    #[serde(rename = "diskMiB")]
    disk_mib: Option<u64>,
    result_retention_ms: Option<u64>,
}

impl Needs {
    fn memory_mib(&self) -> u64 {
        self.memory_mib.unwrap_or(1)
    }

    fn disk_mib(&self) -> u64 {
        self.disk_mib.unwrap_or(16)
    }

    fn result_retention_ms(&self) -> u64 {
        self.result_retention_ms.unwrap_or(0)
    }

    fn fingerprint(&self) -> String {
        hash::value(&json!({
            "runtime": self.runtime,
            "expectedMs": self.expected_ms,
            "memoryMiB": self.memory_mib(),
            "diskMiB": self.disk_mib(),
            "resultRetentionMs": self.result_retention_ms()
        }))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Site {
    delegation: Option<Delegation>,
    id: String,
    label: String,
    host_sha256: String,
    project_id: Option<String>,
    callers: Vec<String>,
    checks: Vec<String>,
    expires_unix_ms: Option<u64>,
    #[serde(default)]
    revoked: bool,
    os: String,
    arch: String,
    runtimes: Vec<String>,
    observation: Option<Observation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Delegation {
    public_key: String,
    executable_sha256: String,
    config_sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation {
    health: Health,
    valid_until_unix_ms: u64,
    process_until_unix_ms: u64,
    storage_until_unix_ms: u64,
    #[serde(rename = "memoryMiB")]
    memory_mib: u64,
    #[serde(rename = "diskMiB")]
    disk_mib: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Health {
    Ready,
    Busy,
    Stalled,
    Unavailable,
}

pub(super) struct Inventory {
    pub(super) digest: String,
    registry: Registry,
}

impl Inventory {
    pub(super) fn read(loaded: &Loaded) -> Result<Self, String> {
        let path = loaded
            .state_root
            .join(crate::project::layout_types::state_namespace())
            .join("check-sites.json");
        let file = match open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    digest: hash::bytes(b""),
                    registry: Registry::default(),
                });
            }
            Err(_) => return Err("Cannot read the private check site registry".into()),
        };
        validate_file(&file)?;
        if std::fs::canonicalize(&path).ok().as_ref() != Some(&path) {
            return Err("Check site registry must be inside the selected StateRoot".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_REGISTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Cannot read the private check site registry")?;
        if bytes.len() as u64 > MAX_REGISTRY_BYTES {
            return Err("Private check site registry exceeds its byte limit".into());
        }
        let registry: Registry = serde_json::from_slice(&bytes)
            .map_err(|_| "Invalid private check site registry format")?;
        let mut ids = std::collections::BTreeSet::new();
        if registry.version != 1
            || registry.sites.len() > MAX_SITES
            || registry.checks.keys().any(|key| !digest(key))
            || registry.sites.iter().any(|site| {
                !identifier(&site.id)
                    || !digest(&site.host_sha256)
                    || !label(&site.label)
                    || !ids.insert(&site.id)
                    || site.checks.iter().any(|key| !digest(key))
                    || site.delegation.as_ref().is_some_and(|delegate| {
                        !digest(&delegate.executable_sha256)
                            || !digest(&delegate.config_sha256)
                            || !crate::run::remote_check::key(&delegate.public_key)
                    })
            })
        {
            return Err("Invalid or duplicate check site registration".into());
        }
        Ok(Self {
            digest: hash::bytes(&bytes),
            registry,
        })
    }

    pub(super) fn registered(&self) -> Value {
        let sites: Vec<_> = self
            .registry
            .sites
            .iter()
            .map(|site| {
                json!({
                    "site":site.id, "label":site.label, "projectId":site.project_id,
                    "callers":site.callers, "checks":site.checks, "revoked":site.revoked,
                    "expiresUnixMs":site.expires_unix_ms, "observed":site.observation.is_some(),
                    "delegationProtocol":site.delegation.as_ref().map(|_| 1),
                })
            })
            .collect();
        json!({"visibility":"private operator inventory", "sites":sites})
    }

    pub(super) fn delegation(
        &self,
        loaded: &Loaded,
        site_id: &str,
        caller: &str,
        command: &str,
        now: u64,
        launch_timeout: Option<u64>,
    ) -> Result<(crate::run::remote_check::Endpoint, u64), String> {
        let site = self
            .registry
            .sites
            .iter()
            .find(|site| {
                site.id == site_id
                    && site.project_id == loaded.project_id
                    && loaded.agent(caller).is_some()
                    && site.callers.iter().any(|key| key == caller)
                    && site.checks.iter().any(|hash| hash == command)
                    && site.os == "linux"
                    && !site.revoked
                    && site.expires_unix_ms.map_or(true, |expiry| now < expiry)
            })
            .ok_or("Delegation site is outside current project, caller or check authority")?;
        let delegate = site
            .delegation
            .as_ref()
            .ok_or("Site does not support authenticated check delegation")?;
        let storage = site
            .observation
            .as_ref()
            .ok_or("Site has no verified storage lifetime")?;
        if let Some(timeout) = launch_timeout {
            let choices = self.select(loaded, caller, command, timeout, now)?;
            if !choices.iter().any(|choice| {
                choice["site"] == site_id
                    && matches!(
                        choice["state"].as_str(),
                        Some("eligible_local" | "eligible_handoff")
                    )
            }) {
                return Err("Delegation site is ineligible at launch".into());
            }
        }
        Ok((
            crate::run::remote_check::Endpoint {
                site: site.id.clone(),
                host_sha256: site.host_sha256.clone(),
                executable_sha256: delegate.executable_sha256.clone(),
                config_sha256: delegate.config_sha256.clone(),
                public_key: delegate.public_key.clone(),
            },
            storage
                .storage_until_unix_ms
                .min(site.expires_unix_ms.unwrap_or(u64::MAX)),
        ))
    }

    pub(super) fn select(
        &self,
        loaded: &Loaded,
        agent: &str,
        command: &str,
        timeout: u64,
        now: u64,
    ) -> Result<Vec<Value>, String> {
        if loaded.agent(agent).is_none() {
            return Err("Check planning requires a configured agent".into());
        }
        let defaults = Needs::default();
        let needs = self.registry.checks.get(command).unwrap_or(&defaults);
        let context = observer_context::current();
        let available = local_capacity(loaded);
        let evaluation = Evaluation {
            now,
            timeout,
            needs,
            context: &context,
            available,
        };
        Ok(self.registry.sites.iter().filter(|site| {
            site.project_id == loaded.project_id
                && site.callers.iter().any(|caller| caller == agent)
                && site.checks.iter().any(|check| check == command)
        }).map(|site| {
            let local = context["hostSha256"].as_str() == Some(site.host_sha256.as_str());
            let status = evaluation.status(site, local);
            json!({
                "site":site.id, "label":site.label, "state":status,
                "local":local, "expiresUnixMs":site.expires_unix_ms,
                "healthValidUntilUnixMs":site.observation.as_ref().map(|o| o.valid_until_unix_ms),
                "expectedMs":needs.expected_ms,
                "goalCredit": if status == "eligible_local" { "existing_local_rules" } else { "none" }
            })
        }).collect())
    }

    pub(super) fn requirements_sha256(&self, command: &str) -> String {
        let defaults = Needs::default();
        self.registry
            .checks
            .get(command)
            .unwrap_or(&defaults)
            .fingerprint()
    }
}

struct Evaluation<'a> {
    now: u64,
    timeout: u64,
    needs: &'a Needs,
    context: &'a Value,
    available: Option<(u64, u64)>,
}

impl Evaluation<'_> {
    fn status(&self, site: &Site, local: bool) -> &'static str {
        let end = self.now.saturating_add(self.timeout);
        let retained_until = end.saturating_add(self.needs.result_retention_ms());
        if site.revoked {
            return "revoked";
        }
        if site
            .expires_unix_ms
            .is_some_and(|expiry| expiry <= self.now || expiry < end)
        {
            return "expired";
        }
        if site.os != "linux"
            || (local && site.arch != std::env::consts::ARCH)
            || self
                .needs
                .runtime
                .as_ref()
                .is_some_and(|runtime| !site.runtimes.contains(runtime))
            || self
                .needs
                .expected_ms
                .is_some_and(|expected| expected > self.timeout)
        {
            return "incompatible";
        }
        let Some(status) = &site.observation else {
            return "unverified";
        };
        if status.valid_until_unix_ms <= self.now {
            return "stale_health";
        }
        match status.health {
            Health::Ready => {}
            Health::Busy => return "busy",
            Health::Stalled => return "recent_stall",
            Health::Unavailable => return "unavailable",
        }
        if status.process_until_unix_ms < end || status.storage_until_unix_ms < retained_until {
            return "insufficient_lifetime";
        }
        let memory = self.needs.memory_mib();
        let disk = self.needs.disk_mib();
        if status.memory_mib < memory || status.disk_mib < disk {
            return "insufficient_capacity";
        }
        if !local {
            return "eligible_handoff";
        }
        if self.context["state"] != "available" {
            return "unverified";
        }
        match self.available {
            Some((local_memory, local_disk)) if local_memory >= memory && local_disk >= disk => {
                "eligible_local"
            }
            Some(_) => "insufficient_capacity",
            None => "unverified",
        }
    }
}

pub(super) fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
        .ok_or_else(|| "Cannot establish the current execution-site time".into())
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn label(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 80
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'-' | b'_'))
}

fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(unix)]
fn open(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

fn validate_file(file: &File) -> Result<(), String> {
    let metadata = file
        .metadata()
        .map_err(|_| "Cannot inspect the private check site registry")?;
    if !metadata.is_file() {
        return Err("Check site registry must be an ordinary file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 || metadata.uid() != unsafe { libc::geteuid() } {
            return Err(
                "Check site registry must be private and owned by the project operator".into(),
            );
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn local_capacity(loaded: &Loaded) -> Option<(u64, u64)> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let memory = std::fs::read_to_string("/proc/meminfo")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        / 1024;
    let path = CString::new(loaded.state_root.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // statvfs initialized the output on success. On 32-bit targets the
    // multiplication also stays in the nonnegative counter's own width.
    let stats = unsafe { stats.assume_init() };
    let disk = u128::from(stats.f_bavail) * u128::from(stats.f_frsize) / (1024 * 1024);
    Some((memory, u64::try_from(disk).ok()?))
}

#[cfg(not(target_os = "linux"))]
fn local_capacity(_: &Loaded) -> Option<(u64, u64)> {
    None
}
