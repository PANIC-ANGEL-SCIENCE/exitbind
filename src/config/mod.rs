// Loads and validates the selected project configuration.
// Refuses an empty configuration path; see `src/main.rs`.
pub(crate) mod boundary;
pub(crate) mod phase_guidance;
pub(crate) mod profile;
pub(crate) mod types;

use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::project::path::{absolute, file, rel};

pub struct Loaded {
    pub config: Value,
    pub agents: BTreeMap<String, crate::config::types::AgentConfig>,
    /// The validated `orchestration.lead` agent name.
    pub lead: Option<String>,
    pub(crate) architecture_contract: Option<crate::project::architecture::Selection>,
    pub(crate) capabilities: Vec<crate::project::capabilities::Selection>,
    pub(crate) workflows: BTreeMap<String, types::WorkflowConfig>,
    pub(crate) verification_preparation: Option<types::VerificationPreparation>,
    pub path: PathBuf,
    pub control_root: PathBuf,
    pub product_root: PathBuf,
    pub state_root: PathBuf,
    pub mode: crate::project::layout_types::Mode,
    pub project_id: Option<String>,
    pub source: String,
}

impl Loaded {
    pub fn agent(&self, name: &str) -> Option<&crate::config::types::AgentConfig> {
        self.agents.get(name)
    }

    pub fn lead(&self) -> Option<&str> {
        self.lead.as_deref()
    }

    pub(crate) fn roles_for(&self, name: &str) -> BTreeSet<&'static str> {
        let mut roles = BTreeSet::new();
        if self.lead() == Some(name) {
            roles.insert("lead");
        }
        for workflow in self.workflows.values() {
            for (role, names) in [
                ("worker", &workflow.workers),
                ("reviewer", &workflow.reviewers),
                ("adviser", &workflow.advisers),
            ] {
                if names.iter().any(|s| s == name) {
                    roles.insert(role);
                }
            }
        }
        roles
    }
}

const STRING_ARRAY_FIELDS: &[&str] = &[
    "observe",
    "write",
    "commands",
    "memoryRead",
    "memoryWrite",
    "memoryReview",
    "memoryPromote",
    "memoryReject",
    "memoryRevoke",
    "memoryExpire",
    "memoryForget",
    "skills",
];
const MEMORY_SCOPE_FIELDS: &[&str] = &[
    "memoryRead",
    "memoryWrite",
    "memoryReview",
    "memoryPromote",
    "memoryReject",
    "memoryRevoke",
    "memoryExpire",
    "memoryForget",
];
const RETENTION_VALUES: &[&str] = &["task", "until-reviewed", "until-revoked", "explicit-expiry"];
const CROSS_CONTEXT_VALUES: &[&str] = &["none", "same-scope", "protocol-only", "synthetic-only"];

pub fn load(path: Option<&str>) -> Result<Loaded, String> {
    let discovered = if path.is_none() {
        crate::project::portability::discover_config()?
    } else {
        None
    };
    let requested = match path {
        Some(value) => value,
        None => match discovered.as_ref() {
            Some(value) => value
                .to_str()
                .ok_or("discovered configuration is not UTF-8")?,
            None => crate::compatibility::profile().config,
        },
    };
    if requested.trim().is_empty() {
        return Err("configuration path must be a non-empty string".into());
    }
    let requested_path = absolute(Path::new(requested))?;
    let path = fs::canonicalize(requested_path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            // The lead meets this message when it selects Exitbind in a
            // repository that is not configured yet. Name the one owner-owned
            // write and its exact command instead of a bare instruction.
            let caller = crate::compatibility::profile().caller;
            let init = crate::emitted::Route::new(["init", "--mode", "portable", "--root", "."]).shell_text();
            format!(
                "configuration not found: {requested}. This project is not configured for {caller} yet. It needs one owner-approved project write: `{init}` creates {requested}, private ignored state, reviewable role profiles, and project-local guidance. It installs no hook, starts no agent, and grants no host permission. Ask the owner for that write, then run the command again."
            )
        } else {
            error.to_string()
        }
    })?;
    if !path.is_file() {
        return Err(format!("configuration is not a regular file: {requested}"));
    }
    let source = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    from_source(path, source, requested)
}

/// A configuration's bytes read from `source_path` as they apply at the
/// configuration path `at`: roots resolve from `at`, so a byte copy kept
/// elsewhere (the stamped copy beside a lesson ledger) reads as the project
/// it was written for.
/// `path` stays the file the bytes were read from.
pub fn load_bytes_at(source_path: &str, at: &Path) -> Result<Loaded, String> {
    let file = fs::canonicalize(absolute(Path::new(source_path))?)
        .map_err(|error| format!("{source_path}: {error}"))?;
    let source = fs::read_to_string(&file).map_err(|error| format!("{source_path}: {error}"))?;
    let mut loaded = from_source(at.to_path_buf(), source, source_path)?;
    loaded.path = file;
    Ok(loaded)
}

pub(crate) fn from_source(
    path: PathBuf,
    source: String,
    requested: &str,
) -> Result<Loaded, String> {
    let config: Value = serde_json::from_str(&source)
        .map_err(|error| format!("invalid JSON in {requested}: {error}"))?;
    let errors = validate(&config);
    if !errors.is_empty() {
        return Err(format!("invalid configuration:\n- {}", errors.join("\n- ")));
    }
    let agents = crate::config::types::from_validated_agents(&config["agents"])
        .map_err(|error| format!("internal typed configuration projection failed: {error}"))?;
    let layout = crate::project::layout_types::resolve(&path, &config)?;
    let lead = config["orchestration"]["lead"].as_str().map(str::to_owned);
    let architecture_contract = config["project"]
        .get("architectureContract")
        .map(crate::project::architecture::selection)
        .transpose()?;
    let capabilities = config["project"]
        .get("capabilities")
        .map(crate::project::capabilities::selections)
        .transpose()?
        .unwrap_or_default();
    let workflows = serde_json::from_value(config["workflows"].clone())
        .map_err(|e| format!("invalid typed workflow: {e}"))?;
    let verification_preparation = config["project"]
        .get("verificationPreparation")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("invalid typed verification preparation: {e}"))?;
    Ok(Loaded {
        config,
        agents,
        lead,
        architecture_contract,
        capabilities,
        workflows,
        verification_preparation,
        path,
        control_root: layout.control_root,
        product_root: layout.product_root,
        state_root: layout.state_root,
        mode: layout.mode,
        project_id: layout.project_id,
        source,
    })
}

pub fn validate(config: &Value) -> Vec<String> {
    let Some(root) = config.as_object() else {
        return vec!["root must be an object".into()];
    };
    let mut errors = Vec::new();
    reject_unknown(
        root,
        &[
            "$schema",
            "version",
            "project",
            "orchestration",
            "memory",
            "agents",
            "workflows",
        ],
        "configuration",
        &mut errors,
    );
    if config["version"] != 1 {
        errors.push("version must be 1".into());
    }
    validate_project(&config["project"], &mut errors);
    validate_orchestration(&config["orchestration"], &mut errors);
    crate::memory::policy::validate(&config["memory"], &mut errors);

    let agents = config["agents"].as_object();
    if agents.is_none() || agents.is_some_and(Map::is_empty) {
        errors.push("agents must contain at least one named agent".into());
    } else if let Some(agents) = agents {
        let mut native_names = BTreeMap::new();
        for (name, agent) in agents {
            validate_agent(name, agent, &mut errors);
            if agent.is_object() {
                let native = native_name(name, agent);
                if valid_native_name(&native) {
                    if let Some(previous) = native_names.insert(native, name.clone()) {
                        errors.push(format!(
                            "agents.{name}.nativeName collides with agent '{previous}'"
                        ));
                    }
                }
            }
        }
        if let Some(lead) = config["orchestration"]["lead"].as_str() {
            if !agents.contains_key(lead) {
                errors.push(format!(
                    "orchestration.lead references unknown agent '{lead}'"
                ));
            }
        }
    }

    match config["workflows"].as_object() {
        None => errors.push("workflows must contain at least one workflow".into()),
        Some(workflows) if workflows.is_empty() => {
            errors.push("workflows must contain at least one workflow".into())
        }
        Some(workflows) => {
            for (name, workflow) in workflows {
                validate_workflow(name, workflow, agents, &mut errors);
            }
        }
    }
    errors
}

fn validate_project(value: &Value, errors: &mut Vec<String>) {
    let Some(project) = value.as_object() else {
        errors.push("project.root must be a string".into());
        return;
    };
    reject_unknown(
        project,
        &[
            "root",
            "mode",
            "id",
            "architectureContract",
            "productContext",
            "capabilities",
            "adviserFloor",
            "verificationPreparation",
            "verificationInputContract",
        ],
        "project",
        errors,
    );
    if let Some(selected) = project.get("architectureContract") {
        crate::project::architecture::validate_selection(selected, errors);
    }
    if let Some(selected) = project.get("productContext") {
        crate::project::product_context::validate(selected, errors);
    }
    if let Some(selected) = project.get("capabilities") {
        if let Err(error) = crate::project::capabilities::selections(selected) {
            errors.push(format!("project.capabilities: {error}"));
        }
    }
    if let Some(floor) = project.get("adviserFloor") {
        validate_adviser_floor(floor, project.get("capabilities"), errors);
    }
    if let Some(selected) = project.get("verificationPreparation") {
        let valid = selected.as_object().is_some_and(|value| {
            value.len() == 3
                && value.get("version").and_then(Value::as_u64) == Some(1)
                && value.get("pythonBytecode").and_then(Value::as_str) == Some("disabled")
                && value.get("scratch").and_then(Value::as_str) == Some("taskOwned")
        });
        if !valid {
            errors.push("project.verificationPreparation must be {version: 1, pythonBytecode: 'disabled', scratch: 'taskOwned'}".into());
        }
    }
    if let Some(contract) = project.get("verificationInputContract") {
        crate::run::guidance_continuity::validate_input_contract(contract, errors);
    }
    match project.get("root").and_then(Value::as_str) {
        None => errors.push("project.root must be a string".into()),
        Some(root) if root.trim().is_empty() => {
            errors.push("project.root must be a non-empty path".into())
        }
        Some(root) if root.contains('\0') => {
            errors.push("project.root must not contain NUL bytes".into())
        }
        _ => {}
    }
    if let Some(mode) = project.get("mode") {
        if !mode
            .as_str()
            .is_some_and(|value| matches!(value, "local" | "portable"))
        {
            errors.push("project.mode must be 'local' or 'portable'".into());
        }
    }
    if let Some(id) = project.get("id") {
        if !id.as_str().is_some_and(|value| {
            !value.is_empty()
                && value.len() <= 64
                && value
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        }) {
            errors.push("project.id must be a portable identifier".into());
        }
    }
    match project.get("mode").and_then(Value::as_str) {
        Some("local") => {
            if project.get("id").is_none() {
                errors.push("local projects require project.id".into());
            }
            if project.get("root").and_then(Value::as_str) != Some(".") {
                errors.push("local project.root must be '.' relative to ControlRoot".into());
            }
        }
        Some("portable") if project.get("id").is_some() => {
            errors.push("portable projects must not declare project.id".into());
        }
        _ => {}
    }
}

fn validate_adviser_floor(
    value: &Value,
    selected_capabilities: Option<&Value>,
    errors: &mut Vec<String>,
) {
    let Some(floor) = value.as_object() else {
        errors.push("project.adviserFloor must be an object".into());
        return;
    };
    reject_unknown(
        floor,
        &["version", "bindings"],
        "project.adviserFloor",
        errors,
    );
    if floor.get("version").and_then(Value::as_u64) != Some(1) {
        errors.push("project.adviserFloor.version must be 1".into());
    }
    let Some(bindings) = floor.get("bindings").and_then(Value::as_array) else {
        errors.push("project.adviserFloor.bindings must be a non-empty array".into());
        return;
    };
    if bindings.is_empty() || bindings.len() > 8 {
        errors.push("project.adviserFloor.bindings must contain 1..=8 entries".into());
    }
    let selected_ids = selected_capabilities
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("id").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    for (index, binding) in bindings.iter().enumerate() {
        let label = format!("project.adviserFloor.bindings[{index}]");
        let Some(binding) = binding.as_object() else {
            errors.push(format!("{label} must be an object"));
            continue;
        };
        reject_unknown(
            binding,
            &["host", "model", "reasoningEffort", "requiredCapabilities"],
            &label,
            errors,
        );
        let host = binding.get("host").and_then(Value::as_str);
        let model = binding.get("model").and_then(Value::as_str);
        let effort = binding.get("reasoningEffort").and_then(Value::as_str);
        if !host.is_some_and(|value| matches!(value, "codex" | "claude")) {
            errors.push(format!("{label}.host must be codex or claude"));
        }
        if !model.is_some_and(|value| {
            !value.trim().is_empty()
                && value.trim() == value
                && value.len() <= 128
                && !value.chars().any(char::is_control)
        }) {
            errors.push(format!(
                "{label}.model must be a non-empty exact model identifier of at most 128 bytes"
            ));
        }
        if !effort.is_some_and(|value| {
            matches!(value, "none" | "low" | "medium" | "high" | "xhigh" | "max")
        }) {
            errors.push(format!(
                "{label}.reasoningEffort must be one of none, low, medium, high, xhigh, or max"
            ));
        }
        let Some(capabilities) = binding
            .get("requiredCapabilities")
            .and_then(Value::as_array)
        else {
            errors.push(format!("{label}.requiredCapabilities must be an array"));
            continue;
        };
        if capabilities.len() > 8 {
            errors.push(format!(
                "{label}.requiredCapabilities may contain at most eight ids"
            ));
        }
        let mut capability_ids = BTreeSet::new();
        for capability in capabilities {
            let Some(id) = capability.as_str() else {
                errors.push(format!(
                    "{label}.requiredCapabilities entries must be strings"
                ));
                continue;
            };
            let valid = !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte)
                });
            if !valid || !capability_ids.insert(id) {
                errors.push(format!(
                    "{label}.requiredCapabilities must contain unique portable ids"
                ));
            } else if !selected_ids.contains(id) {
                errors.push(format!(
                    "{label}.requiredCapabilities id '{id}' is not in project.capabilities"
                ));
            }
        }
        if let (Some(host), Some(model), Some(effort)) = (host, model, effort) {
            if !seen.insert((host, model, effort)) {
                errors.push(format!(
                    "{label} duplicates an allowed host/model/reasoningEffort tuple"
                ));
            }
        }
    }
}

fn validate_orchestration(value: &Value, errors: &mut Vec<String>) {
    let Some(orchestration) = value.as_object() else {
        errors.push("orchestration must be an object".into());
        return;
    };
    reject_unknown(
        orchestration,
        &["lead", "maxParallel"],
        "orchestration",
        errors,
    );
    if !is_name(orchestration.get("lead").and_then(Value::as_str)) {
        errors.push("orchestration.lead must be an agent name".into());
    }
    if orchestration
        .get("maxParallel")
        .and_then(Value::as_u64)
        .map_or(true, |value| value == 0)
    {
        errors.push("orchestration.maxParallel must be a positive integer".into());
    }
}

fn validate_agent(name: &str, value: &Value, errors: &mut Vec<String>) {
    if !is_name(Some(name)) {
        errors.push(format!("agent name '{name}' is not portable"));
    }
    let Some(agent) = value.as_object() else {
        errors.push(format!("agents.{name} must be an object"));
        return;
    };
    let mut allowed = vec![
        "profile",
        "purpose",
        "displayName",
        "nativeName",
        "retention",
        "crossContext",
        "runtime",
        phase_guidance::FIELD,
    ];
    allowed.extend_from_slice(STRING_ARRAY_FIELDS);
    reject_unknown(agent, &allowed, &format!("agents.{name}"), errors);
    phase_guidance::validate(name, agent.get(phase_guidance::FIELD), errors);

    if let Some(display) = agent.get("displayName") {
        let valid = display.as_str().is_some_and(|text| {
            !text.is_empty()
                && text.len() <= 80
                && text.trim() == text
                && !text.chars().any(char::is_control)
        });
        if !valid {
            errors.push(format!(
                "agents.{name}.displayName must be a non-empty string of at most 80 characters"
            ));
        }
    }
    if !valid_native_name(&native_name(name, value)) {
        errors.push(format!(
            "agents.{name}.nativeName must match /^[a-z0-9][a-z0-9_]{{0,63}}$/"
        ));
    }
    if value["purpose"]
        .as_str()
        .map_or(true, |purpose| purpose.trim().is_empty())
    {
        errors.push(format!("agents.{name}.purpose must be a non-empty string"));
    }
    match value["profile"].as_str() {
        None => errors.push(format!(
            "agents.{name}.profile must be a non-empty relative path"
        )),
        Some(profile) if profile.trim().is_empty() => errors.push(format!(
            "agents.{name}.profile must be a non-empty relative path"
        )),
        Some(profile) if Path::new(profile).is_absolute() || profile.contains('\0') => errors.push(
            format!("agents.{name}.profile must stay inside the project"),
        ),
        _ => {}
    }
    for field in STRING_ARRAY_FIELDS {
        if agent
            .get(*field)
            .is_some_and(|field_value| !is_string_array(field_value))
        {
            errors.push(format!("agents.{name}.{field} must be an array of strings"));
        }
    }
    for field in MEMORY_SCOPE_FIELDS {
        if agent
            .get(*field)
            .is_some_and(|value| !crate::memory::policy::valid_scope_array(value))
        {
            errors.push(format!(
                "agents.{name}.{field} must contain unique, non-empty exact scopes"
            ));
        }
    }
    if !value["retention"]
        .as_str()
        .is_some_and(|entry| RETENTION_VALUES.contains(&entry))
    {
        errors.push(format!(
            "agents.{name}.retention must be one of: {}",
            RETENTION_VALUES.join(", ")
        ));
    }
    if !value["crossContext"]
        .as_str()
        .is_some_and(|entry| CROSS_CONTEXT_VALUES.contains(&entry))
    {
        errors.push(format!(
            "agents.{name}.crossContext must be one of: {}",
            CROSS_CONTEXT_VALUES.join(", ")
        ));
    }
    if let Some(runtime) = agent.get("runtime") {
        validate_runtime(name, runtime, errors);
    }
}

fn validate_runtime(name: &str, value: &Value, errors: &mut Vec<String>) {
    let Some(runtime) = value.as_object() else {
        errors.push(format!("agents.{name}.runtime must be an object"));
        return;
    };
    let fields = ["host", "model", "reasoningEffort", "fallback"];
    reject_unknown(runtime, &fields, &format!("agents.{name}.runtime"), errors);
    for field in BINDING_FIELDS {
        if runtime
            .get(*field)
            .is_some_and(|value| value.as_str().map_or(true, |entry| entry.trim().is_empty()))
        {
            errors.push(format!(
                "agents.{name}.runtime.{field} must be a non-empty string"
            ));
        }
    }
    // A fallback is an alternate execution binding for this same agent: it can
    // move where a role runs, never which contract it runs. Naming another
    // agent is refused outright, so no configuration can substitute a second
    // profile, purpose, or boundary for the one the plan selected.
    match runtime.get("fallback") {
        None => {}
        Some(Value::String(declined)) if declined == "none" => {}
        Some(Value::Object(binding)) => validate_fallback_binding(name, binding, errors),
        Some(_) => errors.push(format!(
            "agents.{name}.runtime.fallback must be \"none\" or an alternate runtime binding of host, model, and reasoningEffort"
        )),
    }
}

const BINDING_FIELDS: &[&str] = &["host", "model", "reasoningEffort"];

fn validate_fallback_binding(name: &str, binding: &Map<String, Value>, errors: &mut Vec<String>) {
    reject_unknown(
        binding,
        BINDING_FIELDS,
        &format!("agents.{name}.runtime.fallback"),
        errors,
    );
    for field in BINDING_FIELDS {
        if binding
            .get(*field)
            .is_some_and(|value| value.as_str().map_or(true, |entry| entry.trim().is_empty()))
        {
            errors.push(format!(
                "agents.{name}.runtime.fallback.{field} must be a non-empty string"
            ));
        }
    }
    if !BINDING_FIELDS
        .iter()
        .any(|field| binding.get(*field).and_then(Value::as_str).is_some())
    {
        errors.push(format!(
            "agents.{name}.runtime.fallback must bind at least one of host, model, or reasoningEffort"
        ));
    }
}

fn validate_workflow(
    name: &str,
    value: &Value,
    agents: Option<&Map<String, Value>>,
    errors: &mut Vec<String>,
) {
    if !is_name(Some(name)) {
        errors.push(format!("workflow name '{name}' is not portable"));
    }
    let Some(workflow) = value.as_object() else {
        errors.push(format!("workflows.{name} must be an object"));
        return;
    };
    reject_unknown(
        workflow,
        &["advisers", "workers", "reviewers"],
        &format!("workflows.{name}"),
        errors,
    );
    for field in ["advisers", "workers", "reviewers"] {
        let Some(values) = workflow.get(field) else {
            continue;
        };
        if !is_string_array(values) {
            errors.push(format!(
                "workflows.{name}.{field} must be an array of agent names"
            ));
            continue;
        }
        for agent_name in values.as_array().into_iter().flatten() {
            let agent_name = agent_name.as_str().unwrap_or_default();
            if agents.map_or(true, |known| !known.contains_key(agent_name)) {
                errors.push(format!(
                    "workflows.{name}.{field} references unknown agent '{agent_name}'"
                ));
            }
        }
    }
}

fn reject_unknown(
    object: &Map<String, Value>,
    allowed: &[&str],
    prefix: &str,
    errors: &mut Vec<String>,
) {
    let allowed: BTreeSet<&str> = allowed.iter().copied().collect();
    for key in object.keys() {
        if !allowed.contains(key.as_str()) {
            errors.push(format!("{prefix}.{key} is not allowed"));
        }
    }
}

fn is_string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|items| items.iter().all(Value::is_string))
}

pub fn is_name(value: Option<&str>) -> bool {
    value.is_some_and(|name| {
        !name.is_empty()
            && name
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_alphanumeric())
            && name.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
            })
    })
}

fn valid_native_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        && value.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

pub fn native_name(name: &str, agent: &Value) -> String {
    agent["nativeName"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| name.to_lowercase().replace('-', "_"))
}

#[cfg(test)]
mod adviser_floor_tests {
    use super::validate_adviser_floor;
    use serde_json::json;

    fn validate(value: serde_json::Value) -> Vec<String> {
        let capabilities = json!([{"id":"review-lens"}]);
        let mut errors = Vec::new();
        validate_adviser_floor(&value, Some(&capabilities), &mut errors);
        errors
    }

    #[test]
    fn floor_requires_explicit_exact_bindings_and_registered_capabilities() {
        let valid = json!({"version":1,"bindings":[{
            "host":"codex","model":"gpt-approved","reasoningEffort":"xhigh",
            "requiredCapabilities":["review-lens"]
        }]});
        assert!(validate(valid).is_empty());

        for invalid in [
            json!({"version":1,"bindings":[{"host":"unknown","model":"gpt-approved","reasoningEffort":"xhigh","requiredCapabilities":[]}]}),
            json!({"version":1,"bindings":[{"host":"codex","model":" ","reasoningEffort":"xhigh","requiredCapabilities":[]}]}),
            json!({"version":1,"bindings":[{"host":"codex","model":"gpt-approved","reasoningEffort":"mystery","requiredCapabilities":[]}]}),
            json!({"version":1,"bindings":[{"host":"codex","model":"gpt-approved","reasoningEffort":"xhigh","requiredCapabilities":["not-selected"]}]}),
            json!({"version":1,"bindings":[{"host":"codex","model":"gpt-approved","reasoningEffort":"xhigh","requiredCapabilities":[]}],"fallback":"guess"}),
        ] {
            assert!(!validate(invalid).is_empty());
        }
    }

    #[test]
    fn floor_rejects_duplicate_bindings_and_unknown_security_values() {
        let duplicate = json!({"version":1,"bindings":[
            {"host":"codex","model":"gpt-approved","reasoningEffort":"xhigh","requiredCapabilities":[]},
            {"host":"codex","model":"gpt-approved","reasoningEffort":"xhigh","requiredCapabilities":[]}
        ]});
        assert!(validate(duplicate)
            .iter()
            .any(|error| error.contains("duplicates an allowed")));
        assert!(validate(json!({"version":2,"bindings":[]}))
            .iter()
            .any(|error| error.contains("version must be 1")));
    }
}
