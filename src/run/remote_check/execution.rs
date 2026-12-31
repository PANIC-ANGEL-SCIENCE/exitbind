// Owns the receiver's one-shot checker execution and capture.
// Requires verified authority and independent matching inputs; see `src/run/remote_check.rs`.
//! Recorder execution never opens the original Work or Goal.

use super::{protocol::Request, Loaded};
use serde_json::Value;

pub(crate) fn execute(
    loaded: &Loaded,
    authorize: impl Fn(&Request, u64, Option<u64>) -> Result<(), String>,
) -> Result<Value, String> {
    #[cfg(target_os = "linux")]
    return implementation::execute(loaded, authorize);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (loaded, authorize);
        Err("Delegated check recording requires Linux".into())
    }
}

#[cfg(target_os = "linux")]
mod implementation {
    use super::super::{keep, namespace, now, protocol::*, read, read_input, ssh};
    use super::*;
    use crate::evidence::hash;
    use crate::run::{capture, inputs, observer_context};
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use std::time::{Duration, Instant};

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Saved {
        receipt: Receipt,
        stdout: Option<String>,
        stderr: Option<String>,
    }

    pub(super) fn execute(
        loaded: &Loaded,
        authorize: impl Fn(&Request, u64, Option<u64>) -> Result<(), String>,
    ) -> Result<Value, String> {
        let signed: Signed = read_input(CONTROL_BYTES)?;
        let request: Request = parse_payload(&signed.payload)?;
        if !request.validate()
            || loaded.project_id != request.project
            || loaded.mode != crate::project::layout_types::Mode::Local
            || !request.observer.matches_local(loaded)
        {
            return Err("Request is incompatible with this isolated registered recorder".into());
        }
        authorize(&request, now()?, None)?;
        ssh::verify(
            &request.origin.public_key,
            ssh::ADMISSION,
            &signed.payload,
            &signed.signature,
        )?;
        let check_inputs = || -> Result<(), String> {
            use crate::work::check_recording::delegated::{refusal, Refusal};
            let observed = inputs::fingerprint(loaded)?;
            if observed != request.inputs {
                return Err(refusal(
                    loaded,
                    None,
                    Refusal::Inputs,
                    Some(&request.inputs),
                    Some(&observed),
                ));
            }
            let checker = crate::session_goal::requirements::checker_input(
                loaded,
                &request.checker.path,
                &request.command,
            )?;
            if checker != request.checker {
                return Err(refusal(
                    loaded,
                    None,
                    Refusal::Checker,
                    Some(&request.checker.sha256),
                    Some(&checker.sha256),
                ));
            }
            Ok(())
        };
        let directory = namespace();
        let slot = request.slot();
        let claim = format!("{directory}/record-{slot}.request");
        let stored = format!("{directory}/record-{slot}.receipt");
        if let Some(saved) = read(loaded, &claim, CONTROL_BYTES as u64)? {
            return replay(loaded, &signed.payload, &request, &saved, &stored);
        }
        let start = now()?;
        authorize(&request, start, Some(remaining(&request, start)?))?;
        check_inputs()?;
        match keep(loaded, &claim, signed.payload.as_bytes()) {
            Ok(true) => {}
            result => {
                if let Some(saved) = read(loaded, &claim, CONTROL_BYTES as u64)? {
                    return replay(loaded, &signed.payload, &request, &saved, &stored);
                }
                result?;
                return Err("Previously reserved recorder claim is unreadable".into());
            }
        }
        // An acknowledged or unacknowledged claim is final for this slot.
        check_inputs()?;
        let start = now()?;
        let timeout = remaining(&request, start)?;
        authorize(&request, start, Some(timeout))?;
        let operation = capture::ObservationRequest {
            command: request.command.clone(),
            working_dir: loaded.product_root.clone(),
            artifact_dir: loaded.state_root.join(directory),
            state_root: loaded.state_root.clone(),
            deadline: Instant::now() + Duration::from_millis(timeout),
            timeout_ms: timeout,
            operation_id: hash::text(&signed.payload),
            capture: capture::CapturePolicy::FINITE,
            retain_partial: true,
            durable_proof: None,
            preparation: None,
        };
        let capture = capture::capture_observed_command_with_control(&operation, || {
            authorize(&request, now()?, None)
        });
        let finish = now()?;
        let (duration_ms, verdict, stdout, stderr) =
            retain_capture(capture, finish > request.deadline_unix_ms)?;
        if matches!(&verdict, Verdict::Completed { .. }) {
            check_inputs()?;
            authorize(&request, now()?, None)?;
        }
        let saved = Saved {
            receipt: Receipt {
                protocol: PROTOCOL,
                request_sha256: hash::text(&signed.payload),
                host_sha256: request.observer.host_sha256.clone(),
                context: observer_context::current(),
                producer: crate::producer::build_identity(),
                started_unix_ms: start,
                finished_unix_ms: finish,
                duration_ms,
                verdict,
            },
            stdout,
            stderr,
        };
        if !saved.receipt.validate(&request, &signed.payload) {
            return Err("Recorder outcome does not match its exact admission".into());
        }
        keep(loaded, &stored, canonical(&saved)?.as_bytes())?;
        transfer(loaded, &saved)
    }

    fn remaining(request: &Request, time: u64) -> Result<u64, String> {
        if time < request.admitted_unix_ms || time >= request.deadline_unix_ms {
            return Err("Delegated request is outside its frozen execution deadline".into());
        }
        Ok(request.deadline_unix_ms - time)
    }

    fn replay(
        loaded: &Loaded,
        payload: &str,
        request: &Request,
        claim: &[u8],
        path: &str,
    ) -> Result<Value, String> {
        if !payload.as_bytes().starts_with(claim) {
            return Err("Conflicting delegated request for an occupied recorder slot".into());
        }
        let completed_claim = claim.len() == payload.len();
        let result = if completed_claim {
            read(loaded, path, CONTROL_BYTES as u64)?
        } else {
            None
        };
        let Some(bytes) = result else {
            return Ok(
                json!({"state": "admitted_result_unknown", "requestSha256": hash::text(payload)}),
            );
        };
        let saved: Saved = serde_json::from_slice(&bytes)
            .map_err(|_| "Retained recorder outcome is incomplete")?;
        if !saved.receipt.validate(request, payload) {
            return Err("Retained recorder outcome does not match its admission".into());
        }
        transfer(loaded, &saved)
    }

    type Captured = (u64, Verdict, Option<String>, Option<String>);

    fn retain_capture(
        result: Result<capture::CapturedCheck, capture::ObservationError>,
        late: bool,
    ) -> Result<Captured, String> {
        let captured = match result {
            Ok(captured) => captured,
            Err(error) => {
                let facts = error.facts();
                let termination_known = facts["termination"] == "ended";
                let verdict = if facts["deadlineExceeded"] == true {
                    Verdict::Timeout { termination_known }
                } else {
                    Verdict::ObservationFailed {
                        process_started: facts["processStarted"] == true,
                        termination_known,
                    }
                };
                return Ok((
                    facts["durationMs"].as_u64().unwrap_or(0),
                    verdict,
                    None,
                    None,
                ));
            }
        };
        if !captured.group_ended || late {
            let verdict = if !captured.group_ended {
                Verdict::ObservationFailed {
                    process_started: true,
                    termination_known: false,
                }
            } else {
                Verdict::Timeout {
                    termination_known: true,
                }
            };
            capture::cleanup_capture(&captured)?;
            return Ok((captured.duration_ms, verdict, None, None));
        }
        let (stdout, out_path) = install(
            &captured.stdout_temp,
            &captured.stdout_final,
            &captured.stdout_artifact,
        )?;
        let (stderr, err_path) = install(
            &captured.stderr_temp,
            &captured.stderr_final,
            &captured.stderr_artifact,
        )?;
        let process = serde_json::from_value(capture::observed_result(&captured.status)?)
            .map_err(|_| "Recorder produced an invalid process result")?;
        capture::cleanup_capture(&captured)?;
        Ok((
            captured.duration_ms,
            Verdict::Completed {
                process,
                stdout,
                stderr,
            },
            Some(out_path),
            Some(err_path),
        ))
    }

    fn install(
        temporary: &Option<std::path::PathBuf>,
        final_path: &Option<std::path::PathBuf>,
        artifact: &Option<Value>,
    ) -> Result<(Stream, String), String> {
        let artifact = artifact
            .as_ref()
            .ok_or("Delegated capture evidence is missing")?;
        capture::install_capture(
            temporary
                .as_ref()
                .ok_or("Delegated capture temporary stream is missing")?,
            final_path
                .as_ref()
                .ok_or("Delegated capture final stream path is missing")?,
        )?;
        Ok((
            Stream {
                bytes: artifact["bytes"]
                    .as_u64()
                    .ok_or("Capture size is invalid")?,
                sha256: artifact["sha256"]
                    .as_str()
                    .ok_or("Capture identity is missing")?
                    .to_owned(),
            },
            artifact["path"]
                .as_str()
                .ok_or("Capture path is missing")?
                .to_owned(),
        ))
    }

    fn encode(loaded: &Loaded, path: Option<&str>, stream: &Stream) -> Result<String, String> {
        let path = path.ok_or("Retained capture path is missing")?;
        let bytes = read(loaded, path, CAPTURE_BYTES)?.ok_or("Retained capture is missing")?;
        if !stream.matches(&bytes) {
            use crate::work::check_recording::delegated::{refusal, Refusal};
            return Err(refusal(
                loaded,
                None,
                Refusal::Capture,
                Some(&stream.sha256),
                Some(&hash::bytes(&bytes)),
            ));
        }
        Ok(hex(&bytes))
    }

    fn transfer(loaded: &Loaded, saved: &Saved) -> Result<Value, String> {
        let (stdout, stderr) =
            if let Verdict::Completed { stdout, stderr, .. } = &saved.receipt.verdict {
                (
                    encode(loaded, saved.stdout.as_deref(), stdout)?,
                    encode(loaded, saved.stderr.as_deref(), stderr)?,
                )
            } else {
                (String::new(), String::new())
            };
        Ok(json!({"payload": canonical(&saved.receipt)?, "stdout": stdout, "stderr": stderr}))
    }
}
