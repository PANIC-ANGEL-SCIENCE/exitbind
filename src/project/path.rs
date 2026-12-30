// Resolves project paths and reads confined file bytes.
// Refuses paths that cannot be canonicalized; see `src/project/mod.rs`.
use std::fs;
#[cfg(unix)]
use std::io;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

mod digest_observation;
pub(crate) mod inputs;
pub(crate) use digest_observation::{secure_digest_observation, secure_page_observation};

pub fn file(root: &Path, requested: &str) -> Result<PathBuf, String> {
    if requested.contains('\0') || Path::new(requested).is_absolute() {
        return Err(format!("path escapes project root: {requested}"));
    }
    let real_root = fs::canonicalize(root)
        .map_err(|_| format!("project root does not exist: {}", root.display()))?;
    let candidate = normalize_lexical(&root.join(requested));
    let real_candidate = fs::canonicalize(candidate).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("declared file does not exist: {requested}")
        } else {
            error.to_string()
        }
    })?;
    if !real_candidate.starts_with(real_root) {
        return Err(format!("path escapes project root: {requested}"));
    }
    if !real_candidate.is_file() {
        return Err(format!("declared path is not a regular file: {requested}"));
    }
    Ok(real_candidate)
}

pub fn rel(root: &Path, path: &Path) -> Result<String, String> {
    let root = fs::canonicalize(root)
        .map_err(|error| format!("project root cannot be canonicalized: {error}"))?;
    let path = match fs::canonicalize(path) {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match fs::symlink_metadata(path) {
                Ok(_) => return Err("path cannot be canonicalized".into()),
                Err(missing) if missing.kind() == std::io::ErrorKind::NotFound => {}
                Err(other) => return Err(other.to_string()),
            }
            let parent = path.parent().ok_or("path has no parent")?;
            let parent = fs::canonicalize(parent)
                .map_err(|error| format!("path parent cannot be canonicalized: {error}"))?;
            parent.join(path.file_name().ok_or("path has no file name")?)
        }
        Err(error) => return Err(error.to_string()),
    };
    let relative = path
        .strip_prefix(&root)
        .map_err(|_| "path escapes project root".to_string())?;
    let rendered = relative
        .to_str()
        .ok_or("project-relative path is not valid UTF-8")?
        .replace('\\', "/");
    if rendered.is_empty() || rendered == "." || rendered == ".." || rendered.starts_with("../") {
        return Err("path escapes project root".into());
    }
    Ok(rendered)
}

pub fn absolute(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(normalize_lexical(path))
    } else {
        Ok(normalize_lexical(
            &std::env::current_dir()
                .map_err(|error| format!("current directory cannot be resolved: {error}"))?
                .join(path),
        ))
    }
}

pub(crate) enum SecureBytesResult {
    Bytes(Vec<u8>),
    Absent(String),
    Unsafe(String),
    Unreadable(String),
    #[cfg(not(unix))]
    Unsupported(String),
}

pub(crate) enum ByteReadPhase {
    SecureOpen,
    FirstRead,
    Confirmation,
}

impl SecureBytesResult {
    fn into_result(self) -> Result<Vec<u8>, String> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::Absent(error) | Self::Unsafe(error) | Self::Unreadable(error) => Err(error),
            #[cfg(not(unix))]
            Self::Unsupported(error) => Err(error),
        }
    }
}

/// Read one project-relative regular file through no-follow directory handles.
pub fn secure_bytes(root: &Path, requested: &str, label: &str) -> Result<Vec<u8>, String> {
    secure_bytes_result(root, requested, label, true, None, false).into_result()
}

/// Read one project-relative regular file and retain the descriptor-level
/// observation for callers that need to distinguish absence from unsafe paths.
pub(crate) fn secure_bytes_observation(
    root: &Path,
    requested: &str,
    label: &str,
) -> SecureBytesResult {
    secure_bytes_result(root, requested, label, false, None, false)
}

/// The same no-follow observation with a bound on both descriptor reads.
pub(crate) fn secure_bytes_observation_bounded(
    root: &Path,
    requested: &str,
    label: &str,
    max_bytes: u64,
) -> SecureBytesResult {
    secure_bytes_result(root, requested, label, false, Some(max_bytes), false)
}

/// Read a bounded journal twice, using the opened file's size only to reserve capacity.
#[cfg(unix)]
pub(crate) fn secure_bytes_observation_sized(
    root: &Path,
    requested: &str,
    label: &str,
    max_bytes: u64,
    mut phase: impl FnMut(ByteReadPhase),
) -> SecureBytesResult {
    let opened = secure_open_with_metadata(root, requested, label, false, false);
    phase(ByteReadPhase::SecureOpen);
    let (file, metadata) = match opened {
        Ok(opened) => opened,
        Err(error) => return error,
    };
    let capacity = usize::try_from(metadata.len().min(max_bytes).saturating_add(1)).unwrap_or(0);
    observe_bytes(file, label, Some(max_bytes), false, capacity, phase)
}

#[cfg(not(unix))]
pub(crate) fn secure_bytes_observation_sized(
    root: &Path,
    requested: &str,
    label: &str,
    max_bytes: u64,
    _phase: impl FnMut(ByteReadPhase),
) -> SecureBytesResult {
    secure_bytes_observation_bounded(root, requested, label, max_bytes)
}

/// Managed product content must not alias protected private state. Check the
/// actual opened descriptor before reading and again before returning bytes.
pub(crate) fn secure_bytes_observation_single_link_bounded(
    root: &Path,
    requested: &str,
    label: &str,
    max_bytes: u64,
) -> SecureBytesResult {
    secure_bytes_result(root, requested, label, false, Some(max_bytes), true)
}

#[cfg(unix)]
fn secure_bytes_result(
    root: &Path,
    requested: &str,
    label: &str,
    canonicalize_root: bool,
    max_bytes: Option<u64>,
    single_link: bool,
) -> SecureBytesResult {
    let file = match secure_open(root, requested, label, canonicalize_root, single_link) {
        Ok(file) => file,
        Err(error) => return error,
    };
    observe_bytes(file, label, max_bytes, single_link, 0, |_| {})
}

#[cfg(unix)]
fn read_observation(file: &mut fs::File, limit: u64, capacity: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // A failed reservation falls back to the ordinary growth path.
    let _ = bytes.try_reserve_exact(capacity);
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(unix)]
fn observe_bytes(
    mut file: fs::File,
    label: &str,
    max_bytes: Option<u64>,
    single_link: bool,
    capacity: usize,
    mut phase: impl FnMut(ByteReadPhase),
) -> SecureBytesResult {
    use std::os::unix::fs::MetadataExt;
    let limit = max_bytes.unwrap_or(u64::MAX).saturating_add(1);
    let first = read_observation(&mut file, limit, capacity);
    phase(ByteReadPhase::FirstRead);
    let bytes = match first {
        Ok(bytes) => bytes,
        Err(error) => return classify_io_error(error, label),
    };
    let confirmation_capacity = if capacity == 0 {
        0
    } else {
        bytes
            .len()
            .saturating_add(1)
            .min(usize::try_from(limit).unwrap_or(usize::MAX))
    };
    let confirmation = file
        .seek(SeekFrom::Start(0))
        .and_then(|_| read_observation(&mut file, limit, confirmation_capacity));
    let error = match confirmation {
        Err(error) => Some(classify_io_error(error, label)),
        Ok(confirmed)
            if max_bytes
                .is_some_and(|max| bytes.len() as u64 > max || confirmed.len() as u64 > max) =>
        {
            Some(SecureBytesResult::Unreadable(format!(
                "{label} exceeds its byte bound"
            )))
        }
        Ok(confirmed) if confirmed != bytes => Some(SecureBytesResult::Unreadable(format!(
            "{label} changed while reading"
        ))),
        Ok(_) => None,
    };
    phase(ByteReadPhase::Confirmation);
    if let Some(error) = error {
        return error;
    }
    if single_link {
        match file.metadata() {
            Ok(info) if info.is_file() && info.nlink() == 1 => {}
            Ok(_) => return SecureBytesResult::Unsafe(format!("{label} must remain single-link")),
            Err(error) => return classify_io_error(error, label),
        }
    }
    SecureBytesResult::Bytes(bytes)
}

#[cfg(unix)]
fn secure_open(
    root: &Path,
    requested: &str,
    label: &str,
    canonicalize_root: bool,
    single_link: bool,
) -> Result<fs::File, SecureBytesResult> {
    secure_open_with_metadata(root, requested, label, canonicalize_root, single_link)
        .map(|(file, _)| file)
}

#[cfg(unix)]
fn secure_open_with_metadata(
    root: &Path,
    requested: &str,
    label: &str,
    canonicalize_root: bool,
    single_link: bool,
) -> Result<(fs::File, fs::Metadata), SecureBytesResult> {
    use std::fs::File;
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::io::{AsRawFd, FromRawFd};

    let (directory, file_name) = secure_parent(root, requested, label, canonicalize_root)?;
    let descriptor = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            file_name.as_ptr(),
            libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if descriptor < 0 {
        let error = io::Error::last_os_error();
        return Err(classify_io_error(error, label));
    }
    let file = unsafe { File::from_raw_fd(descriptor) };
    match file.metadata() {
        Ok(info) if info.is_file() && (!single_link || info.nlink() == 1) => Ok((file, info)),
        Ok(_) => Err(SecureBytesResult::Unsafe(format!(
            "{label} must be a regular file"
        ))),
        Err(error) => Err(classify_io_error(error, label)),
    }
}

/// Create a private file exclusively beneath existing no-follow directories.
/// Neither symlink aliases nor a concurrently created leaf are overwritten.
#[cfg(unix)]
pub(crate) fn secure_create_new(
    root: &Path,
    requested: &str,
    label: &str,
) -> Result<fs::File, String> {
    use std::os::unix::io::{AsRawFd, FromRawFd};
    let (directory, file_name) = secure_parent(root, requested, label, false)
        .map_err(|error| error.into_result().unwrap_err())?;
    let descriptor = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            file_name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if descriptor < 0 {
        return Err(format!("{label}: {}", io::Error::last_os_error()));
    }
    Ok(unsafe { fs::File::from_raw_fd(descriptor) })
}

#[cfg(unix)]
fn secure_parent(
    root: &Path,
    requested: &str,
    label: &str,
    canonicalize_root: bool,
) -> Result<(fs::File, std::ffi::CString), SecureBytesResult> {
    use std::ffi::CString;
    use std::fs::{File, OpenOptions};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::{AsRawFd, FromRawFd};
    if requested.trim().is_empty() || requested.contains('\0') || Path::new(requested).is_absolute()
    {
        return Err(SecureBytesResult::Unsafe(format!(
            "path escapes project root: {label}"
        )));
    }
    let components = Path::new(requested)
        .components()
        .filter_map(|component| match component {
            Component::CurDir => None,
            Component::Normal(value) => Some(Ok(value)),
            _ => Some(Err(SecureBytesResult::Unsafe(format!(
                "path escapes project root: {label}"
            )))),
        })
        .collect::<Result<Vec<_>, SecureBytesResult>>();
    let components = match components {
        Ok(components) => components,
        Err(error) => return Err(error),
    };
    let (file_name, parents) = match components.split_last() {
        Some(parts) => parts,
        None => {
            return Err(SecureBytesResult::Unsafe(format!(
                "{label} path must name a project file"
            )))
        }
    };
    let real_root = if canonicalize_root {
        match fs::canonicalize(root) {
            Ok(root) => root,
            Err(_) => {
                return Err(SecureBytesResult::Unreadable(format!(
                    "project root does not exist: {}",
                    root.display()
                )))
            }
        }
    } else {
        root.to_path_buf()
    };
    let mut directory = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(real_root)
    {
        Ok(directory) => directory,
        Err(error) => return Err(classify_io_error(error, label)),
    };
    for component in parents {
        let component = CString::new(component.as_bytes())
            .map_err(|_| SecureBytesResult::Unsafe(format!("path escapes project root: {label}")));
        let component = match component {
            Ok(component) => component,
            Err(error) => return Err(error),
        };
        let descriptor = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                component.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if descriptor < 0 {
            let error = io::Error::last_os_error();
            return Err(classify_io_error(error, label));
        }
        directory = unsafe { File::from_raw_fd(descriptor) };
    }
    let file_name = CString::new(file_name.as_bytes())
        .map_err(|_| SecureBytesResult::Unsafe(format!("path escapes project root: {label}")));
    let file_name = match file_name {
        Ok(file_name) => file_name,
        Err(error) => return Err(error),
    };
    Ok((directory, file_name))
}

#[cfg(not(unix))]
fn secure_bytes_result(
    _: &Path,
    _: &str,
    label: &str,
    _: bool,
    _: Option<u64>,
    _: bool,
) -> SecureBytesResult {
    SecureBytesResult::Unsupported(format!(
        "{label} secure reading requires Unix no-follow support"
    ))
}

#[cfg(unix)]
fn classify_io_error(error: io::Error, label: &str) -> SecureBytesResult {
    let message = format!("{label}: {error}");
    match error.raw_os_error() {
        Some(libc::ENOENT) => SecureBytesResult::Absent(message),
        Some(libc::ELOOP | libc::ENOTDIR) => SecureBytesResult::Unsafe(message),
        _ => SecureBytesResult::Unreadable(message),
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn sized_observation_confirms_exact_bytes_and_enforces_the_bound() {
        let root = crate::test_root::temp("sized-byte-observation");
        let path = root.join("journal");
        let original = b"abcd";
        fs::write(&path, original).unwrap();
        assert!(matches!(
            secure_bytes_observation_sized(&root, "journal", "journal", 4, |_| {}),
            SecureBytesResult::Bytes(bytes) if bytes == original
        ));

        for (changed, refusal) in [
            (&b"abce"[..], "changed while reading"),
            (&b"abc"[..], "changed while reading"),
            (&b"abcde"[..], "exceeds its byte bound"),
        ] {
            fs::write(&path, original).unwrap();
            let observation =
                secure_bytes_observation_sized(&root, "journal", "journal", 4, |phase| {
                    if matches!(phase, ByteReadPhase::FirstRead) {
                        fs::write(&path, changed).unwrap();
                    }
                });
            assert!(
                matches!(observation, SecureBytesResult::Unreadable(error) if error.ends_with(refusal))
            );
        }
    }

    #[test]
    fn relative_path_allows_only_a_missing_leaf_under_a_real_parent() {
        let root = crate::test_root::temp("project-path");
        assert_eq!(
            rel(&root, &root.join("future.jsonl")).unwrap(),
            "future.jsonl"
        );
        assert!(rel(&root, &root.join("missing/future.jsonl")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_rejects_non_utf8_evidence_names() {
        use std::os::unix::ffi::OsStringExt;

        let root = crate::test_root::temp("project-path-utf8");
        let path = root.join(std::ffi::OsString::from_vec(vec![b'a', 0xff]));
        assert!(rel(&root, &path).unwrap_err().contains("not valid UTF-8"));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn secure_observation_distinguishes_missing_from_unsafe_components() {
        use std::os::unix::fs::symlink;

        let base = crate::test_root::temp("project-path-secure");
        let root = base.join("root");
        let outside = base.join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();

        let requested = ".agents/skills/soulmate/SKILL.md";
        assert!(matches!(
            secure_bytes_observation(&root, requested, "managed project skill"),
            SecureBytesResult::Absent(_)
        ));

        fs::create_dir_all(root.join(".agents")).unwrap();
        fs::write(outside.join("SKILL.md"), b"outside").unwrap();
        symlink(&outside, root.join(".agents/skills")).unwrap();
        assert!(matches!(
            secure_bytes_observation(&root, requested, "managed project skill"),
            SecureBytesResult::Unsafe(_)
        ));

        fs::remove_file(root.join(".agents/skills")).unwrap();
        fs::create_dir_all(root.join(".agents/skills/soulmate")).unwrap();
        symlink(
            outside.join("SKILL.md"),
            root.join(".agents/skills/soulmate/SKILL.md"),
        )
        .unwrap();
        assert!(matches!(
            secure_bytes_observation(&root, requested, "managed project skill"),
            SecureBytesResult::Unsafe(_)
        ));

        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }
}
