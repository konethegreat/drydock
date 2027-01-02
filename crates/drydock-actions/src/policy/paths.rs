//! Hardcoded protected path denylist and canonical path verification.
//!
//! All mutating file actions pass through this module before execution.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Reason a target path was rejected by the deterministic path policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRejection {
    pub code: &'static str,
    pub message: String,
}

/// Normalizes a path string to forward slashes, lowercase, without trailing slashes.
pub fn normalize_for_match(path: &str) -> String {
    let stripped = path.strip_prefix(r"\\?\").unwrap_or(path);
    stripped
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// Lexically resolves `.` and `..` segments without touching the filesystem.
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Canonicalizes an existing path (following symlinks/junctions) or lexically normalizes
/// the nearest missing suffix so traversal attacks cannot bypass the denylist.
pub fn resolve_canonical_path(raw_path: &str) -> PathBuf {
    let path = Path::new(raw_path);
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    // Walk upwards until an existing ancestor can be canonicalized, then append remainder.
    let mut tail = Vec::new();
    let mut cur = path;
    while !cur.exists() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        } else {
            break;
        }
        match cur.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => cur = parent,
            _ => return lexical_normalize(path),
        }
    }
    let mut base = fs::canonicalize(cur).unwrap_or_else(|_| lexical_normalize(cur));
    for segment in tail.into_iter().rev() {
        base.push(segment);
    }
    lexical_normalize(&base)
}

/// Evaluates whether a path string is safe to target with quarantine or recycle actions.
///
/// `protected_roots` allows callers to inject Drydock's own journal and quarantine directories.
pub fn check_path_allowed(
    raw_path: &str,
    protected_roots: &[PathBuf],
) -> Result<PathBuf, PathRejection> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(PathRejection {
            code: "empty_path",
            message: "Target path cannot be empty".to_string(),
        });
    }

    let raw_norm = normalize_for_match(trimmed);
    if is_raw_device(&raw_norm) {
        return Err(PathRejection {
            code: "raw_device",
            message: format!("Refusing to target raw device path: {trimmed}"),
        });
    }
    if let Some(reason) = matches_os_protected_prefix(&raw_norm) {
        return Err(PathRejection {
            code: "os_protected_path",
            message: format!("{reason}: {trimmed}"),
        });
    }

    let resolved = resolve_canonical_path(trimmed);
    let norm = normalize_for_match(&resolved.to_string_lossy());

    if is_drive_or_fs_root(&norm) {
        return Err(PathRejection {
            code: "filesystem_root",
            message: format!("Refusing to target filesystem root: {trimmed}"),
        });
    }

    if is_raw_device(&norm) {
        return Err(PathRejection {
            code: "raw_device",
            message: format!("Resolved path points to raw device: {norm}"),
        });
    }

    if let Some(reason) = matches_os_protected_prefix(&norm) {
        return Err(PathRejection {
            code: "os_protected_path",
            message: format!("{reason}: {trimmed}"),
        });
    }

    if matches_user_root_wipe(&norm) {
        return Err(PathRejection {
            code: "user_root_wipe",
            message: format!("Refusing to remove user profile or library root: {trimmed}"),
        });
    }

    if matches_credential_store(&norm) {
        return Err(PathRejection {
            code: "credential_store",
            message: format!("Refusing to target credential or key store: {trimmed}"),
        });
    }

    if matches_drydock_internal(&norm) {
        return Err(PathRejection {
            code: "drydock_internal",
            message: format!("Refusing to target Drydock rollback or quarantine state: {trimmed}"),
        });
    }

    for extra in protected_roots {
        let extra_norm = normalize_for_match(&extra.to_string_lossy());
        if !extra_norm.is_empty()
            && (norm == extra_norm || norm.starts_with(&format!("{extra_norm}/")))
        {
            return Err(PathRejection {
                code: "drydock_internal",
                message: format!("Refusing to target protected Drydock directory: {trimmed}"),
            });
        }
    }

    Ok(resolved)
}

fn is_raw_device(norm: &str) -> bool {
    norm.starts_with("//./physicaldrive")
        || norm.starts_with("/dev/sd")
        || norm.starts_with("/dev/nvme")
        || norm.starts_with("/dev/disk")
        || norm.starts_with("/dev/hd")
}

fn is_drive_or_fs_root(norm: &str) -> bool {
    if norm.is_empty() || norm == "/" {
        return true;
    }
    let bytes = norm.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn matches_os_protected_prefix(norm: &str) -> Option<&'static str> {
    let win_suffixes = [
        "/windows",
        "/program files",
        "/program files (x86)",
        "/programdata/microsoft/windows defender",
        "/recovery",
        "/boot",
        "/efi",
    ];
    let bytes = norm.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
        let after_drive = &norm[2..];
        for suffix in win_suffixes {
            if after_drive == suffix || after_drive.starts_with(&format!("{suffix}/")) {
                return Some("Protected Windows system path");
            }
        }
    }

    let unix_prefixes = [
        "/system", "/usr", "/bin", "/sbin", "/etc", "/boot", "/lib", "/lib64", "/proc", "/sys",
    ];
    for prefix in unix_prefixes {
        if norm == prefix || norm.starts_with(&format!("{prefix}/")) {
            return Some("Protected Unix system path");
        }
    }
    None
}

fn matches_user_root_wipe(norm: &str) -> bool {
    // Match `c:/users/<name>` or `/home/<name>` or `/users/<name>` and immediate library roots.
    let protected_libs = [
        "desktop",
        "documents",
        "pictures",
        "videos",
        "music",
        "downloads",
        "onedrive",
    ];
    let parts: Vec<&str> = norm.split('/').filter(|p| !p.is_empty()).collect();

    // Windows: ["c:", "users", "<name>"] or ["c:", "users", "<name>", "<lib>"]
    if parts.len() == 3 && parts[0].ends_with(':') && parts[1] == "users" {
        return true;
    }
    if parts.len() == 4
        && parts[0].ends_with(':')
        && parts[1] == "users"
        && protected_libs.contains(&parts[3])
    {
        return true;
    }

    // Unix/macOS: ["home"|"users", "<name>"] or with one library folder
    if parts.len() == 2 && (parts[0] == "home" || parts[0] == "users") {
        return true;
    }
    if parts.len() == 3
        && (parts[0] == "home" || parts[0] == "users")
        && protected_libs.contains(&parts[2])
    {
        return true;
    }
    false
}

fn matches_credential_store(norm: &str) -> bool {
    let markers = [
        "/.ssh",
        "/.gnupg",
        "/.aws",
        "/.kube",
        "/microsoft/credentials",
        "/microsoft/protect",
        "/login data",
        "/keychains",
        "/studio.db",
    ];
    markers
        .iter()
        .any(|m| norm.ends_with(m) || norm.contains(&format!("{m}/")))
}

fn matches_drydock_internal(norm: &str) -> bool {
    norm.ends_with("/.drydock-quarantine")
        || norm.contains("/.drydock-quarantine/")
        || norm.ends_with("/drydock-journal.db")
        || norm.ends_with("/drydock-audit.jsonl")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn blocks_windows_and_unix_system_paths() {
        assert_eq!(
            check_path_allowed(r"C:\Windows\System32\cmd.exe", &[])
                .unwrap_err()
                .code,
            "os_protected_path"
        );
        assert_eq!(
            check_path_allowed(r"c:\program files\App\bin", &[])
                .unwrap_err()
                .code,
            "os_protected_path"
        );
        assert_eq!(
            check_path_allowed("/etc/passwd", &[]).unwrap_err().code,
            "os_protected_path"
        );
    }

    #[test]
    fn blocks_roots_raw_devices_and_traversal() {
        assert_eq!(
            check_path_allowed(r"C:\", &[]).unwrap_err().code,
            "filesystem_root"
        );
        assert_eq!(
            check_path_allowed(r"\\.\PhysicalDrive0", &[])
                .unwrap_err()
                .code,
            "raw_device"
        );
        assert_eq!(
            check_path_allowed(r"D:\safe\..\..\Windows\System32", &[])
                .unwrap_err()
                .code,
            "os_protected_path"
        );
    }

    #[test]
    fn blocks_user_root_wipes_and_credential_stores() {
        assert_eq!(
            check_path_allowed(r"C:\Users\alice\Documents", &[])
                .unwrap_err()
                .code,
            "user_root_wipe"
        );
        assert_eq!(
            check_path_allowed(r"C:\Users\alice\Downloads", &[])
                .unwrap_err()
                .code,
            "user_root_wipe"
        );
        assert_eq!(
            check_path_allowed(r"C:\Users\alice\.ssh\id_ed25519", &[])
                .unwrap_err()
                .code,
            "credential_store"
        );
        assert_eq!(
            check_path_allowed(
                r"C:\Users\alice\AppData\Roaming\agentos-studio\studio.db",
                &[]
            )
            .unwrap_err()
            .code,
            "credential_store"
        );
    }

    #[test]
    fn blocks_drydock_internal_and_injected_protected_roots() {
        let dir = tempdir().unwrap();
        let protected = dir.path().join("journal_dir");
        fs::create_dir_all(&protected).unwrap();
        let inside = protected.join("entry.json");
        assert_eq!(
            check_path_allowed(&inside.to_string_lossy(), std::slice::from_ref(&protected))
                .unwrap_err()
                .code,
            "drydock_internal"
        );
        assert_eq!(
            check_path_allowed(r"D:\data\.drydock-quarantine\session-1", &[])
                .unwrap_err()
                .code,
            "drydock_internal"
        );
    }

    #[test]
    fn allows_legitimate_cache_and_build_artifact_paths() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("project").join("target");
        fs::create_dir_all(&target).unwrap();
        assert!(check_path_allowed(&target.to_string_lossy(), &[]).is_ok());
        assert!(check_path_allowed(r"C:\Users\alice\Downloads\old-installer.msi", &[]).is_ok());
    }
}
