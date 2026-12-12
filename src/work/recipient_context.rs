// Resolves current recipient instructions for readable Work detail.
// Refuses changed or oversized profiles; see `src/work/readable.rs`.
//! Current recipient instructions for the existing readable detail owner.
use crate::{
    config::Loaded,
    evidence::hash,
    project::{agent_context, agent_rules, path},
};
use serde_json::{json, Value};

const MAX_PROFILE_BYTES: usize = 16 * 1024;

/// All recipient surfaces use configured native names; a packet's task name
/// identifies a task and is not a configured host-agent selector.
pub(crate) fn identity(loaded: &Loaded, next: &Value) -> Value {
    let native = next["agent"]
        .as_str()
        .and_then(|name| loaded.agent(name).map(|agent| agent.native_name(name)));
    json!({"role":next["role"],"agent":next["agent"],"nativeName":native,
        "assignment":next["assignment"],"actor":next["resolvedActor"]})
}

/// The current public section pages the complete instructions independently
/// of the grouped response and its inline profile limit.
pub(crate) fn section(loaded: &Loaded, next: &Value) -> Result<Value, String> {
    let mut value = read(loaded, next)?;
    if value["available"] != true || value["profile"]["complete"] == true {
        return Ok(value);
    }
    let name = next["agent"].as_str().ok_or("current recipient missing")?;
    let agent = loaded
        .agent(name)
        .ok_or("current recipient not configured")?;
    let bytes = path::secure_bytes(&loaded.control_root, &agent.profile, "recipient profile")?;
    if bytes.len() > 64 * 1024 || hash::bytes(&bytes) != value["profile"]["sha256"] {
        return Err("recipient profile changed or exceeds the complete section bound".into());
    }
    let content = String::from_utf8(bytes).map_err(|_| "recipient profile is not UTF-8")?;
    value["profile"]["content"] = json!(content);
    value["profile"]["complete"] = json!(true);
    value["profile"]["access"] = Value::Null;
    value["profile"]["reason"] = Value::Null;
    value["complete"] = json!(true);
    Ok(value)
}

pub(in crate::work) fn read(loaded: &Loaded, next: &Value) -> Result<Value, String> {
    if let Err(reason) = crate::memory::contextual::assert_assignment(loaded, &next["packet"]) {
        return Ok(json!({"available":false,"complete":true,
            "reason":"contextual_memory_selection_changed","detail":reason}));
    }
    let Some(name) = next["agent"].as_str() else {
        return Ok(json!({"complete": true, "available": false}));
    };
    let agent = loaded
        .agent(name)
        .ok_or("current recipient is not configured")?;
    let bytes = path::secure_bytes(&loaded.control_root, &agent.profile, "recipient profile")?;
    let digest = hash::bytes(&bytes);
    if next["packet"]["guidanceContinuityProtocol"].as_u64()
        != Some(crate::run::guidance_continuity::PROTOCOL)
        && next["packet"]["profile"]["sha256"].is_string()
        && next["packet"]["profile"]["sha256"] != digest
    {
        return Err(
            "recipient profile changed during work detail; refresh the current assignment".into(),
        );
    }
    let content = if bytes.len() <= MAX_PROFILE_BYTES {
        std::str::from_utf8(&bytes).ok()
    } else {
        None
    };
    let profile = json!({"path": agent.profile, "sha256": digest, "bytes": bytes.len(),
        "complete": content.is_some(), "content": content,
        "reason": if content.is_some() { Value::Null } else { json!("oversized_or_non_utf8") },
        "access": if content.is_some() { Value::Null } else { profile_access(loaded, name) }});
    let rules = agent_rules::detail_projection(&agent_context::current_rules(loaded)?)?;
    let mut result = json!({"complete": content.is_some(), "available": true,
        "agent": name, "role": next["role"], "nativeName": agent.native_name(name),
        "displayName": agent.display_name.as_deref().unwrap_or(name), "purpose":agent.purpose,
        "configurationSha256": hash::text(&loaded.source), "profile": profile,
        "rules": rules,
        "declaredBoundary": next["packet"]["declaredBoundary"],
        "authority": "read-only delivery; declarations do not grant host permissions"});
    if let Some(architecture) = crate::project::architecture::delivery(loaded, &next["packet"])? {
        result["architectureContract"] = architecture;
    }
    if let Some(context) = crate::project::product_context::assignment(loaded, &next["packet"]) {
        result["productContext"] = context;
    }
    if let Some(host) = agent.runtime.host.as_deref() {
        if let Some(capabilities) =
            crate::project::capabilities::delivery(loaded, &next["packet"], host)?
        {
            result["capabilities"] = capabilities;
        }
    }
    result["guidance"] = agent_context::guidance_for_assignment(
        loaded,
        name,
        next["packet"]["goal"].as_str(),
        next["packet"]["runtime"]["host"]
            .as_str()
            .or(agent.runtime.host.as_deref())
            .unwrap_or(""),
        10 * 1024,
        &next["packet"],
    )?;
    // Keep the established field readable for existing Work detail clients;
    // the canonical shared item projection above is used by every new surface.
    if let Some(lessons) = crate::memory::lessons::delivery(
        loaded,
        name,
        next["packet"]["goal"].as_str().unwrap_or(""),
    )? {
        result["projectLessons"] = lessons;
    }
    if let Some(specialist) = crate::project::specialists::delivery(
        loaded,
        name,
        next["role"].as_str().unwrap_or(""),
        next["packet"]["goal"].as_str().unwrap_or(""),
        next["packet"]["runtime"]["host"].as_str().unwrap_or(""),
    )? {
        result["specialistExperience"] = specialist;
    }
    crate::memory::contextual::assert_assignment(loaded, &next["packet"])?;
    Ok(result)
}

/// The read route for a profile too large to deliver inline.
fn profile_access(loaded: &Loaded, name: &str) -> Value {
    let mut access = crate::emitted::Route::new(["profile", name])
        .config(&loaded.path)
        .within(1024)
        .command_json();
    access["readOnly"] = json!(true);
    access
}
