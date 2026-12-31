// Defines the bounded, signed delegation exchange.
// Refuses unsupported versions and incomplete receipts; see `src/run/remote_check.rs`.
//! Typed request and receipt payloads. Private signing keys are never inputs.

use crate::{config::Loaded, evidence::hash, run::observer_context};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

pub(super) const CAPTURE_BYTES: u64 = crate::run_value::MAX_CAPTURE_BYTES;
pub(super) const CONTROL_BYTES: usize = 64 * 1024;
pub(super) const TRANSFER_BYTES: usize = CONTROL_BYTES + 4 * CAPTURE_BYTES as usize;
pub(super) const PROTOCOL: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Endpoint {
    pub(crate) site: String,
    pub(crate) host_sha256: String,
    pub(crate) executable_sha256: String,
    pub(crate) config_sha256: String,
    pub(crate) public_key: String,
}

impl Endpoint {
    pub(super) fn matches_local(&self, loaded: &Loaded) -> bool {
        let context = observer_context::current();
        context["state"] == "available"
            && context["hostSha256"] == self.host_sha256
            && crate::producer::build_identity()["executableSha256"] == self.executable_sha256
            && hash::text(&loaded.source) == self.config_sha256
    }

    fn valid(&self) -> bool {
        identifier(&self.site)
            && digest(&self.host_sha256)
            && digest(&self.executable_sha256)
            && digest(&self.config_sha256)
            && key(&self.public_key)
    }
}

pub(crate) fn key(value: &str) -> bool {
    let Some(body) = value.strip_prefix("ssh-ed25519 ") else {
        return false;
    };
    body.len() == 68
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

pub(super) fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Requirement {
    pub(crate) id: String,
    pub(crate) revision: u64,
    pub(crate) text_sha256: String,
    pub(crate) source_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GoalBinding {
    pub(crate) goal_id: String,
    pub(crate) revision: u64,
    pub(crate) event_sha256: String,
    pub(crate) requirements: Vec<Requirement>,
}

pub(crate) struct Authorization {
    pub(crate) origin: Endpoint,
    pub(crate) observer: Endpoint,
    pub(crate) expires_unix_ms: u64,
    pub(crate) requirements_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(super) protocol: u32,
    pub(crate) origin: Endpoint,
    pub(crate) observer: Endpoint,
    pub(super) project: Option<String>,
    pub(crate) caller: String,
    pub(super) work: String,
    pub(super) run_id: String,
    pub(super) attempt: u64,
    pub(super) head: String,
    pub(super) target: String,
    pub(super) subject: String,
    pub(super) inputs: String,
    pub(super) goal: GoalBinding,
    pub(super) checker: crate::session_goal::requirements::CheckerInput,
    pub(super) command: String,
    pub(crate) command_sha256: String,
    pub(super) policy_sha256: String,
    pub(crate) requirements_sha256: String,
    pub(super) admitted_unix_ms: u64,
    pub(super) timeout_ms: u64,
    pub(super) deadline_unix_ms: u64,
    pub(crate) expires_unix_ms: u64,
}

impl Request {
    pub(super) fn validate(&self) -> bool {
        self.protocol == PROTOCOL
            && self.origin.valid()
            && self.observer.valid()
            && self.origin.host_sha256 != self.observer.host_sha256
            && self.origin.public_key != self.observer.public_key
            && self.origin.site != self.observer.site
            && identifier(&self.caller)
            && self.work.strip_prefix("smw_").is_some_and(digest)
            && self.attempt > 0
            && [
                &self.run_id,
                &self.head,
                &self.target,
                &self.subject,
                &self.inputs,
                &self.checker.sha256,
                &self.policy_sha256,
                &self.requirements_sha256,
            ]
            .into_iter()
            .all(|s| digest(s))
            && identifier(&self.goal.goal_id)
            && self.goal.revision > 0
            && digest(&self.goal.event_sha256)
            && (1..=32).contains(&self.goal.requirements.len())
            && self.goal.requirements.iter().all(|item| {
                !item.id.is_empty()
                    && item.id.len() <= 64
                    && item.revision > 0
                    && digest(&item.text_sha256)
                    && digest(&item.source_sha256)
            })
            && !self.checker.path.is_empty()
            && !self.command.trim().is_empty()
            && self.command.len() <= 4096
            && !self.command.contains('\0')
            && self.command_sha256 == hash::text(&self.command)
            && (1..=crate::run::check_observation::MAX_TIMEOUT_MS).contains(&self.timeout_ms)
            && self.admitted_unix_ms.checked_add(self.timeout_ms) == Some(self.deadline_unix_ms)
            && self.expires_unix_ms > self.deadline_unix_ms
    }

    pub(super) fn slot(&self) -> String {
        hash::value(&json!({
            "origin": self.origin.host_sha256,
            "project": self.project,
            "work": self.work,
        }))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Signed {
    pub(super) payload: String,
    pub(super) signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Stream {
    pub(super) sha256: String,
    pub(super) bytes: u64,
}

impl Stream {
    pub(super) fn matches(&self, data: &[u8]) -> bool {
        self.bytes == data.len() as u64 && self.sha256 == hash::bytes(data)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub(super) enum Process {
    Exit { code: u8 },
    Signal { signal: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "state", deny_unknown_fields)]
pub(super) enum Verdict {
    Completed {
        process: Process,
        stdout: Stream,
        stderr: Stream,
    },
    Timeout {
        termination_known: bool,
    },
    ObservationFailed {
        process_started: bool,
        termination_known: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    pub(super) protocol: u32,
    pub(super) request_sha256: String,
    pub(super) host_sha256: String,
    pub(super) context: Value,
    pub(super) producer: Value,
    pub(super) started_unix_ms: u64,
    pub(super) finished_unix_ms: u64,
    pub(super) duration_ms: u64,
    pub(super) verdict: Verdict,
}

impl Receipt {
    pub(super) fn validate(&self, request: &Request, request_text: &str) -> bool {
        self.protocol == PROTOCOL
            && self.request_sha256 == hash::text(request_text)
            && self.host_sha256 == request.observer.host_sha256
            && self.context["hostSha256"] == self.host_sha256
            && observer_context::valid(&self.context)
            && self.producer["executableSha256"] == request.observer.executable_sha256
            && self.producer["os"] == "linux"
            && self.producer["name"] == "exitbind"
            && self.producer["version"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
            && self.started_unix_ms >= request.admitted_unix_ms
            && self.started_unix_ms < request.deadline_unix_ms
            && self.finished_unix_ms >= self.started_unix_ms
            && self.finished_unix_ms < request.expires_unix_ms
            && match &self.verdict {
                Verdict::Completed {
                    process,
                    stdout,
                    stderr,
                } => {
                    !matches!(process, Process::Signal { signal: 0 })
                        && [stdout, stderr]
                            .into_iter()
                            .all(|s| s.bytes <= CAPTURE_BYTES && digest(&s.sha256))
                        && self.finished_unix_ms <= request.deadline_unix_ms
                        && self.duration_ms <= request.timeout_ms
                }
                _ => true,
            }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transfer {
    pub(super) payload: String,
    pub(super) signature: String,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

pub(super) fn canonical<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

pub(super) fn parse_payload<T: DeserializeOwned + Serialize>(text: &str) -> Result<T, String> {
    if text.len() > CONTROL_BYTES / 2 {
        return Err("Delegation payload exceeds its byte limit".into());
    }
    let value = serde_json::from_str(text).map_err(|_| "Invalid delegation payload")?;
    if canonical(&value)? != text {
        return Err("Delegation payload requires the original canonical bytes".into());
    }
    Ok(value)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        text.push(DIGITS[usize::from(byte >> 4)] as char);
        text.push(DIGITS[usize::from(byte & 15)] as char);
    }
    text
}

pub(super) fn decode(text: &str) -> Result<Vec<u8>, String> {
    if text.len() as u64 > 2 * CAPTURE_BYTES || text.len() % 2 != 0 {
        return Err("Delegation capture exceeds its limit or is incomplete".into());
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let nibble = |b: u8| match b {
                b'0'..=b'9' => Ok(b - b'0'),
                b'a'..=b'f' => Ok(b - b'a' + 10),
                _ => Err("Delegation capture is not lowercase hexadecimal"),
            };
            Ok(nibble(pair[0])? * 16 + nibble(pair[1])?)
        })
        .collect::<Result<Vec<_>, &str>>()
        .map_err(str::to_owned)
}
