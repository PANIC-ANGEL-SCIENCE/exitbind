// Verifies an OpenSSH signature under one pinned operator key.
// Refuses other namespaces and keys; see `src/run/remote_check/protocol.rs`.
//! Read-only OpenSSH verification. This module has no signing surface.

pub(super) const ADMISSION: &str = "exitbind-check-admission-v1";
pub(super) const RECEIPT: &str = "exitbind-check-receipt-v1";

#[cfg(target_os = "linux")]
pub(super) fn verify(
    public_key: &str,
    namespace: &str,
    payload: &str,
    signature: &str,
) -> Result<(), String> {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::process::{Command, Stdio};

    if !super::protocol::key(public_key)
        || signature.len() > 4096
        || !signature.starts_with("-----BEGIN SSH SIGNATURE-----\n")
        || !signature.ends_with("-----END SSH SIGNATURE-----\n")
    {
        return Err("Delegation signature or registered key is invalid".into());
    }
    // The verifier receives only public material on anonymous descriptors.
    // No path from the check, transport or registry is opened by ssh-keygen.
    let allowed = public_file(format!("exitbind {public_key}\n").as_bytes())?;
    let signature = public_file(signature.as_bytes())?;
    let allowed_path = format!("/proc/self/fd/{}", allowed.as_raw_fd());
    let signature_path = format!("/proc/self/fd/{}", signature.as_raw_fd());
    let mut command = Command::new("/usr/bin/ssh-keygen");
    command
        .env_clear()
        .args([
            "-Y",
            "verify",
            "-f",
            &allowed_path,
            "-I",
            "exitbind",
            "-n",
            namespace,
            "-s",
            &signature_path,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Pass the two descriptors to this child only. Keep CLOEXEC in the
    // parent so a concurrent spawn cannot accidentally inherit them.
    use std::os::unix::process::CommandExt;
    let fds = [allowed.as_raw_fd(), signature.as_raw_fd()];
    unsafe {
        command.pre_exec(move || {
            for fd in fds {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = command
        .spawn()
        .map_err(|_| "OpenSSH signature verifier is unavailable")?;
    let written = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(payload.as_bytes()).is_ok());
    let status = child
        .wait()
        .map_err(|_| "Cannot read the OpenSSH verification status")?;
    if !written || !status.success() {
        return Err("Delegation signature verification failed".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn public_file(bytes: &[u8]) -> Result<std::fs::File, String> {
    use std::io::{Seek, SeekFrom, Write};
    use std::os::fd::FromRawFd;
    let name = b"exitbind-public-verification\0";
    let fd = unsafe { libc::memfd_create(name.as_ptr().cast(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err("Cannot open anonymous OpenSSH verification input".into());
    }
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    file.write_all(bytes)
        .and_then(|()| file.seek(SeekFrom::Start(0)))
        .map_err(|_| "Cannot prepare OpenSSH verification input")?;
    Ok(file)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn verify(_: &str, _: &str, _: &str, _: &str) -> Result<(), String> {
    Err("Delegated checks require the Linux OpenSSH verifier".into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn openssh_ed25519_public_line_has_the_registered_shape() {
        // A syntactically complete line is still only a proposed public key.
        let body = "A".repeat(68);
        assert!(crate::run::remote_check::protocol::key(&format!(
            "ssh-ed25519 {body}"
        )));
        assert!(!crate::run::remote_check::protocol::key(&format!(
            "ssh-ed25519 {body}\nextra"
        )));
    }
}
