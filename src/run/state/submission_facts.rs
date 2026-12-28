// Converts validated replay into the facts used to decide a submission.
// Refuses incomplete governor projections; see `src/run/state.rs`.
use super::*;
use crate::kernel::governor::Phase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::run) enum RunStatus {
    Running,
    Accepted,
    Rejected,
    Blocked,
}

#[derive(Debug)]
enum Governor {
    Unmarked,
    Active(Governed),
}

#[derive(Debug)]
pub(in crate::run) struct Governed {
    pub(in crate::run) phase: Phase,
    pub(in crate::run) spent: u64,
    pub(in crate::run) head: Option<String>,
    pub(in crate::run) lineage: Option<String>,
}

#[derive(Debug)]
pub(in crate::run) struct SubmissionFacts {
    status: RunStatus,
    governor: Governor,
}

impl SubmissionFacts {
    /// The start and projection must come from the same validated replay.
    pub(in crate::run) fn from_replay(start: &Value, state: &Value) -> Result<Self, String> {
        let status = match state.get("status").and_then(Value::as_str) {
            Some("running") => RunStatus::Running,
            Some("accepted") => RunStatus::Accepted,
            Some("rejected") => RunStatus::Rejected,
            Some("blocked") => RunStatus::Blocked,
            _ => return Err("run state has invalid status".into()),
        };
        let governor = match (start.get("governor"), state.get("governor")) {
            (None, None) if state.get("governorEvents").is_none() => Governor::Unmarked,
            (Some(marker), Some(projected)) if projected["enabled"].as_bool() == Some(true) => {
                Governor::Active(Governed::from_replay(marker, projected, state)?)
            }
            _ => return Err("run governor state does not match the start marker".into()),
        };
        Ok(Self { status, governor })
    }

    pub(in crate::run) fn governed(&self) -> Option<&Governed> {
        match &self.governor {
            Governor::Unmarked => None,
            Governor::Active(state) => Some(state),
        }
    }

    pub(in crate::run) fn check_submission(&self) -> Result<(), String> {
        if self
            .governed()
            .is_some_and(|state| state.phase == Phase::Blocked)
        {
            return Err("governor is durably blocked; work result refused".into());
        }
        self.check_running()
    }

    pub(in crate::run) fn check_running(&self) -> Result<(), String> {
        match self.status {
            RunStatus::Running => Ok(()),
            RunStatus::Accepted | RunStatus::Rejected | RunStatus::Blocked => {
                Err("run has already reached a terminal state; no mutation was made".into())
            }
        }
    }

    pub(in crate::run) fn completion(&self) -> Result<Option<&Governed>, String> {
        let governed = self.governed();
        if governed.is_some_and(|state| state.phase != Phase::Ready) {
            return Err(crate::run::GOVERNOR_COMPLETION_REFUSAL.into());
        }
        Ok(governed)
    }
}

impl Governed {
    fn from_replay(marker: &Value, projected: &Value, state: &Value) -> Result<Self, String> {
        let accounting = crate::context::loop_state(projected)?;
        accounting.validate_accounting()?;
        let head = optional_digest(projected, "headSha256")?;
        let lineage = optional_digest(projected, "lineageSha256")?;
        let expected_head = match state.get("governorEvents") {
            None => None,
            Some(events) => Some(
                events
                    .as_array()
                    .and_then(|events| events.last())
                    .and_then(|last| last["eventSha256"].as_str())
                    .ok_or("run governor state has invalid event history")?,
            ),
        };
        if head.as_deref() != expected_head {
            return Err("run governor head does not match its event history".into());
        }
        match projected.get("currentMutation") {
            Some(Value::Null) => {}
            Some(Value::Object(_)) if lineage.is_some() => {}
            Some(Value::Object(_)) => {
                return Err("run governor current mutation is missing its lineage".into());
            }
            _ => return Err("run governor state has invalid current mutation".into()),
        }
        match (marker.get("grantProtocol"), projected.get("grantProtocol")) {
            (None, None) => {}
            (Some(start), Some(current))
                if start.as_u64() == Some(crate::context::GRANT_PROTOCOL_VERSION)
                    && start == current => {}
            _ => return Err("run governor grant protocol does not match the start marker".into()),
        }
        Ok(Self {
            phase: accounting.phase,
            spent: accounting.total_mutations,
            head,
            lineage,
        })
    }
}

fn optional_digest(value: &Value, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(digest)) if is_sha(Some(digest)) => Ok(Some(digest.clone())),
        _ => Err(format!("run governor state has invalid {key}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Value, Value) {
        let start = json!({"governor": {
            "version": 1, "budget": 3, "noInformationLimit": 2,
            "postReplanLimit": 1, "grantProtocol": 1
        }});
        let mut state = json!({"status": "running"});
        assert!(crate::run::carry::initialize_governor(&start, &mut state).unwrap());
        (start, state)
    }

    #[test]
    fn marked_start_cannot_lose_its_governor_projection() {
        let (start, mut state) = fixture();
        state.as_object_mut().unwrap().remove("governor");
        let error = SubmissionFacts::from_replay(&start, &state).unwrap_err();
        assert!(error.contains("does not match the start marker"));
        let legacy = SubmissionFacts::from_replay(&json!({}), &state).unwrap();
        assert!(legacy.check_submission().is_ok());
        assert!(legacy.completion().unwrap().is_none());
    }

    #[test]
    fn required_submission_facts_reject_invalid_projections() {
        let (start, ready) = fixture();
        for (name, malformed) in [
            ("enabled", json!(false)),
            ("enabled", json!("true")),
            ("enabled", Value::Null),
            ("state", json!("new_phase")),
            ("state", json!(true)),
            ("state", Value::Null),
            ("spent", json!("0")),
            ("spent", json!(-1)),
            ("spent", Value::Null),
            ("noInformationStreak", json!("0")),
            ("noInformationStreak", Value::Null),
            ("postReplanSpent", json!(false)),
            ("postReplanSpent", Value::Null),
            ("afterReplan", json!(0)),
            ("afterReplan", Value::Null),
            ("headSha256", json!("a".repeat(64))),
            ("headSha256", json!(true)),
            ("lineageSha256", json!(1)),
            ("currentMutation", json!({})),
            ("currentMutation", json!("missing")),
            ("grantProtocol", json!(2)),
            ("grantProtocol", Value::Null),
        ] {
            let mut state = ready.clone();
            state["governor"][name] = malformed;
            assert!(
                SubmissionFacts::from_replay(&start, &state).is_err(),
                "{name}"
            );
        }
        for name in [
            "enabled",
            "state",
            "spent",
            "noInformationStreak",
            "postReplanSpent",
            "afterReplan",
            "headSha256",
            "lineageSha256",
            "currentMutation",
            "grantProtocol",
        ] {
            let mut state = ready.clone();
            state["governor"].as_object_mut().unwrap().remove(name);
            assert!(
                SubmissionFacts::from_replay(&start, &state).is_err(),
                "{name}"
            );
        }
        for malformed in [Value::Null, json!("unknown"), json!(false)] {
            let mut state = ready.clone();
            state["status"] = malformed;
            assert!(SubmissionFacts::from_replay(&start, &state).is_err());
        }
        let mut state = ready.clone();
        state.as_object_mut().unwrap().remove("status");
        assert!(SubmissionFacts::from_replay(&start, &state).is_err());
        assert!(SubmissionFacts::from_replay(&json!({}), &ready).is_err());
        let orphaned_history = json!({"status": "running", "governorEvents": []});
        assert!(SubmissionFacts::from_replay(&json!({}), &orphaned_history).is_err());
    }

    #[test]
    fn a_submission_consumer_can_distinguish_phases_and_terminal_runs() {
        let (start, mut state) = fixture();
        for (wire, phase) in [
            ("ready", Phase::Ready),
            ("replan_required", Phase::ReplanRequired),
            ("evidence_required", Phase::EvidenceRequired),
            ("blocked", Phase::Blocked),
        ] {
            state["governor"]["state"] = json!(wire);
            state["presentationNote"] = json!({"label": "display-only"});
            let facts = SubmissionFacts::from_replay(&start, &state).unwrap();
            assert_eq!(facts.governed().unwrap().phase, phase);
            assert_eq!(facts.completion().is_ok(), phase == Phase::Ready);
            assert_eq!(facts.check_submission().is_err(), phase == Phase::Blocked);
        }
        for terminal in ["accepted", "rejected", "blocked"] {
            state["status"] = json!(terminal);
            let blocked = SubmissionFacts::from_replay(&start, &state).unwrap();
            assert!(blocked
                .check_submission()
                .unwrap_err()
                .contains("durably blocked"));
            state["governor"]["state"] = json!("ready");
            let ended = SubmissionFacts::from_replay(&start, &state).unwrap();
            assert!(ended
                .check_submission()
                .unwrap_err()
                .contains("terminal state"));
            state["governor"]["state"] = json!("blocked");
        }
    }

    #[test]
    fn exhausted_accounting_requires_a_conservative_phase() {
        let (start, mut state) = fixture();
        state["governor"]["spent"] = json!(2);
        state["governor"]["noInformationStreak"] = json!(2);
        let err = SubmissionFacts::from_replay(&start, &state).unwrap_err();
        assert!(err.contains("inconsistent with its loop accounting"));
        state["governor"]["state"] = json!("replan_required");
        assert!(SubmissionFacts::from_replay(&start, &state).is_ok());

        state["governor"]["spent"] = json!(3);
        state["governor"]["noInformationStreak"] = json!(0);
        state["governor"]["afterReplan"] = json!(true);
        state["governor"]["postReplanSpent"] = json!(1);
        assert!(SubmissionFacts::from_replay(&start, &state).is_err());
        state["governor"]["state"] = json!("evidence_required");
        assert!(SubmissionFacts::from_replay(&start, &state).is_ok());
    }

    #[test]
    fn counters_must_belong_to_the_current_trajectory() {
        let (start, ready) = fixture();
        for (spent, replanned, before_replan, after_replan) in
            [(2, true, 2, 0), (2, false, 0, 1), (0, false, 1, 0)]
        {
            let mut state = ready.clone();
            state["governor"]["spent"] = json!(spent);
            state["governor"]["afterReplan"] = json!(replanned);
            state["governor"]["noInformationStreak"] = json!(before_replan);
            state["governor"]["postReplanSpent"] = json!(after_replan);
            let err = SubmissionFacts::from_replay(&start, &state).unwrap_err();
            assert!(err.contains("counters are inconsistent"));
        }
    }
}
