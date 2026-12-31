// Coordinates one delegated full-check observation on its original Work.
// Refuses incompatible or unverified remote evidence; see `src/run/remote_check/protocol.rs`.
//! The origin alone mutates Work. The recorder retains a separate one-shot claim.

mod execution;
mod integration;
mod protocol;
mod ssh;

pub(crate) use execution::execute;
pub(crate) use integration::{
    admit, apply, blocks_local, complete, import, status, validate_event, verify_inspection,
    ADMITTED, FAILED, FIELD,
};
pub(crate) use protocol::{key, Authorization, Endpoint, GoalBinding, Request, Requirement};

use crate::config::Loaded;
use serde::de::DeserializeOwned;
use std::io::Read;

fn read_input<T: DeserializeOwned>(limit: usize) -> Result<T, String> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read delegation input")?;
    if bytes.len() > limit {
        return Err("Delegation input exceeds its byte limit".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid or incomplete delegation input".into())
}

pub(crate) fn now() -> Result<u64, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|time| u64::try_from(time.as_millis()).ok())
        .ok_or_else(|| "Cannot establish the delegated execution time".into())
}

#[cfg(target_os = "linux")]
fn namespace() -> String {
    format!(
        "{}/delegation",
        crate::project::layout_types::state_namespace()
    )
}

#[cfg(target_os = "linux")]
fn keep(loaded: &Loaded, path: &str, bytes: &[u8]) -> Result<bool, String> {
    use crate::project::private_write::{write_once_outside_project, Written};
    let (directory, leaf) = path
        .rsplit_once('/')
        .ok_or("Delegation record has no parent")?;
    let written = write_once_outside_project(
        &loaded.state_root,
        directory,
        leaf,
        bytes,
        "Delegation record",
    )?;
    // The existing writer syncs the file. Sync the containing directory before
    // the creator uses the new reservation as launch authority.
    std::fs::File::open(loaded.state_root.join(directory))
        .and_then(|directory| directory.sync_all())
        .map_err(|_| "Cannot sync the delegation record directory")?;
    Ok(written == Written::Created)
}

#[cfg(target_os = "linux")]
fn read(loaded: &Loaded, path: &str, bytes: u64) -> Result<Option<Vec<u8>>, String> {
    use crate::project::path::{secure_bytes_observation_single_link_bounded, SecureBytesResult};
    match secure_bytes_observation_single_link_bounded(
        &loaded.state_root,
        path,
        "Delegation record",
        bytes,
    ) {
        SecureBytesResult::Bytes(value) => Ok(Some(value)),
        SecureBytesResult::Absent(_) => Ok(None),
        _ => Err("Cannot verify retained delegation data".into()),
    }
}
