//! Timed quarantine storage manager with SHA-256 integrity verification.
//!
//! Default file removals in Drydock move items here instead of performing permanent unlink.

use chrono::{DateTime, Duration, Utc};
use drydock_core::{DrydockError, DrydockResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Default retention window before quarantined items become eligible for purge.
pub const DEFAULT_RETENTION_DAYS: i64 = 7;

/// Metadata persisted beside every quarantined file or directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuarantineManifest {
    pub quarantine_id: String,
    pub session_id: Uuid,
    pub original_path: String,
    pub stored_name: String,
    pub is_dir: bool,
    pub bytes: u64,
    pub sha256: String,
    pub quarantined_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// Manages Drydock's `.drydock-quarantine` directory.
#[derive(Debug, Clone)]
pub struct QuarantineManager {
    root_dir: PathBuf,
    retention_days: i64,
}

impl QuarantineManager {
    /// Creates a manager storing quarantined items under `root_dir`.
    pub fn new(root_dir: impl Into<PathBuf>, retention_days: i64) -> Self {
        Self {
            root_dir: root_dir.into(),
            retention_days: retention_days.max(1),
        }
    }

    /// Root directory containing quarantined session folders.
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Moves `source_path` into quarantine under `session_id` and writes a verified manifest.
    pub fn quarantine(
        &self,
        session_id: Uuid,
        source_path: &Path,
        available_target_bytes: Option<u64>,
    ) -> DrydockResult<QuarantineManifest> {
        if !source_path.exists() {
            return Err(DrydockError::NotFound(format!(
                "source path does not exist: {}",
                source_path.display()
            )));
        }

        let meta = fs::symlink_metadata(source_path).map_err(|e| DrydockError::Io {
            path: source_path.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        let is_dir = meta.is_dir();
        let (bytes, sha256) = if is_dir {
            hash_and_size_dir(source_path)?
        } else {
            hash_and_size_file(source_path)?
        };

        // Guard against filling the target drive when moving across volumes.
        if let Some(avail) = available_target_bytes {
            let required = bytes.saturating_add(64 * 1024 * 1024);
            if avail < required {
                return Err(DrydockError::PolicyDenied(format!(
                    "Insufficient free space in quarantine volume ({avail} bytes available, {required} required)"
                )));
            }
        }

        let quarantine_id = Uuid::new_v4().to_string();
        let item_dir = self
            .root_dir
            .join(session_id.to_string())
            .join(&quarantine_id);
        fs::create_dir_all(&item_dir).map_err(|e| DrydockError::Io {
            path: item_dir.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;

        let stored_name = source_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("item")
            .to_string();
        let destination = item_dir.join(&stored_name);

        move_path(source_path, &destination, is_dir)?;

        let now = Utc::now();
        let manifest = QuarantineManifest {
            quarantine_id: quarantine_id.clone(),
            session_id,
            original_path: source_path.to_string_lossy().into_owned(),
            stored_name,
            is_dir,
            bytes,
            sha256,
            quarantined_at: now,
            expires_at: now + Duration::days(self.retention_days),
        };
        let manifest_path = item_dir.join("manifest.json");
        let json = serde_json::to_vec_pretty(&manifest)?;
        fs::write(&manifest_path, json).map_err(|e| DrydockError::Io {
            path: manifest_path.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        Ok(manifest)
    }

    /// Lists all manifests currently stored in quarantine, newest first.
    pub fn list(&self) -> DrydockResult<Vec<QuarantineManifest>> {
        let mut manifests = Vec::new();
        if !self.root_dir.exists() {
            return Ok(manifests);
        }
        for session_entry in fs::read_dir(&self.root_dir).map_err(|e| DrydockError::Io {
            path: self.root_dir.to_string_lossy().into_owned(),
            message: e.to_string(),
        })? {
            let session_entry = session_entry.map_err(|e| DrydockError::Io {
                path: self.root_dir.to_string_lossy().into_owned(),
                message: e.to_string(),
            })?;
            if !session_entry.path().is_dir() {
                continue;
            }
            for item_entry in fs::read_dir(session_entry.path()).map_err(|e| DrydockError::Io {
                path: session_entry.path().to_string_lossy().into_owned(),
                message: e.to_string(),
            })? {
                let item_entry = item_entry.map_err(|e| DrydockError::Io {
                    path: session_entry.path().to_string_lossy().into_owned(),
                    message: e.to_string(),
                })?;
                let manifest_path = item_entry.path().join("manifest.json");
                if manifest_path.is_file() {
                    let bytes = fs::read(&manifest_path).map_err(|e| DrydockError::Io {
                        path: manifest_path.to_string_lossy().into_owned(),
                        message: e.to_string(),
                    })?;
                    let manifest: QuarantineManifest = serde_json::from_slice(&bytes)?;
                    manifests.push(manifest);
                }
            }
        }
        manifests.sort_by_key(|a| std::cmp::Reverse(a.quarantined_at));
        Ok(manifests)
    }

    /// Restores a quarantined item to its original path after verifying its SHA-256 digest.
    pub fn restore(&self, session_id: Uuid, quarantine_id: &str) -> DrydockResult<PathBuf> {
        let item_dir = self
            .root_dir
            .join(session_id.to_string())
            .join(quarantine_id);
        let manifest_path = item_dir.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(DrydockError::NotFound(format!(
                "quarantine manifest not found: {quarantine_id}"
            )));
        }
        let raw = fs::read(&manifest_path).map_err(|e| DrydockError::Io {
            path: manifest_path.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        let manifest: QuarantineManifest = serde_json::from_slice(&raw)?;
        let stored_path = item_dir.join(&manifest.stored_name);

        let (_bytes, actual_hash) = if manifest.is_dir {
            hash_and_size_dir(&stored_path)?
        } else {
            hash_and_size_file(&stored_path)?
        };
        if actual_hash != manifest.sha256 {
            return Err(DrydockError::InvalidInput(format!(
                "quarantine integrity check failed for {quarantine_id}: expected {}, got {actual_hash}",
                manifest.sha256
            )));
        }

        let target = PathBuf::from(&manifest.original_path);
        if target.exists() {
            return Err(DrydockError::InvalidInput(format!(
                "restore target already exists: {}",
                target.display()
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| DrydockError::Io {
                path: parent.to_string_lossy().into_owned(),
                message: e.to_string(),
            })?;
        }

        move_path(&stored_path, &target, manifest.is_dir)?;
        let _ = fs::remove_dir_all(&item_dir);
        Ok(target)
    }

    /// Permanently removes only manifests whose `expires_at` is strictly before `now`.
    pub fn purge_expired(&self, now: DateTime<Utc>) -> DrydockResult<usize> {
        let mut purged = 0usize;
        for manifest in self.list()? {
            if manifest.expires_at < now {
                let item_dir = self
                    .root_dir
                    .join(manifest.session_id.to_string())
                    .join(&manifest.quarantine_id);
                if item_dir.exists() {
                    fs::remove_dir_all(&item_dir).map_err(|e| DrydockError::Io {
                        path: item_dir.to_string_lossy().into_owned(),
                        message: e.to_string(),
                    })?;
                    purged += 1;
                }
            }
        }
        Ok(purged)
    }
}

fn hash_and_size_file(path: &Path) -> DrydockResult<(u64, String)> {
    let bytes = fs::read(path).map_err(|e| DrydockError::Io {
        path: path.to_string_lossy().into_owned(),
        message: e.to_string(),
    })?;
    let digest = Sha256::digest(&bytes);
    Ok((bytes.len() as u64, hex::encode(digest)))
}

fn hash_and_size_dir(root: &Path) -> DrydockResult<(u64, String)> {
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    files.sort();
    let mut total = 0u64;
    let mut hasher = Sha256::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        hasher.update(rel.to_string_lossy().replace('\\', "/").as_bytes());
        let data = fs::read(&path).map_err(|e| DrydockError::Io {
            path: path.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        total = total.saturating_add(data.len() as u64);
        hasher.update(&data);
    }
    Ok((total, hex::encode(hasher.finalize())))
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> DrydockResult<()> {
    for entry in fs::read_dir(dir).map_err(|e| DrydockError::Io {
        path: dir.to_string_lossy().into_owned(),
        message: e.to_string(),
    })? {
        let entry = entry.map_err(|e| DrydockError::Io {
            path: dir.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| DrydockError::Io {
            path: path.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(&path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn move_path(src: &Path, dst: &Path, is_dir: bool) -> DrydockResult<()> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    // Cross-volume fallback: copy completely, then remove original.
    if is_dir {
        copy_dir_all(src, dst)?;
        fs::remove_dir_all(src).map_err(|e| DrydockError::Io {
            path: src.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
    } else {
        fs::copy(src, dst).map_err(|e| DrydockError::Io {
            path: dst.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        fs::remove_file(src).map_err(|e| DrydockError::Io {
            path: src.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
    }
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> DrydockResult<()> {
    fs::create_dir_all(dst).map_err(|e| DrydockError::Io {
        path: dst.to_string_lossy().into_owned(),
        message: e.to_string(),
    })?;
    for entry in fs::read_dir(src).map_err(|e| DrydockError::Io {
        path: src.to_string_lossy().into_owned(),
        message: e.to_string(),
    })? {
        let entry = entry.map_err(|e| DrydockError::Io {
            path: src.to_string_lossy().into_owned(),
            message: e.to_string(),
        })?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        if sp.is_dir() {
            copy_dir_all(&sp, &dp)?;
        } else {
            fs::copy(&sp, &dp).map_err(|e| DrydockError::Io {
                path: dp.to_string_lossy().into_owned(),
                message: e.to_string(),
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn quarantines_and_restores_file_byte_identically() {
        let dir = tempdir().unwrap();
        let q_root = dir.path().join(".drydock-quarantine");
        let mgr = QuarantineManager::new(&q_root, DEFAULT_RETENTION_DAYS);

        let src = dir.path().join("cache.bin");
        let payload = b"regenerable-shader-bytes";
        fs::write(&src, payload).unwrap();

        let session_id = Uuid::new_v4();
        let manifest = mgr.quarantine(session_id, &src, None).unwrap();
        assert!(!src.exists());
        assert_eq!(mgr.list().unwrap().len(), 1);

        let restored = mgr.restore(session_id, &manifest.quarantine_id).unwrap();
        assert_eq!(restored, src);
        assert_eq!(fs::read(&src).unwrap(), payload);
        assert!(mgr.list().unwrap().is_empty());
    }

    #[test]
    fn detects_tampered_quarantine_payload_and_refuses_restore() {
        let dir = tempdir().unwrap();
        let q_root = dir.path().join(".drydock-quarantine");
        let mgr = QuarantineManager::new(&q_root, DEFAULT_RETENTION_DAYS);

        let src = dir.path().join("important.tmp");
        fs::write(&src, b"original").unwrap();
        let session_id = Uuid::new_v4();
        let manifest = mgr.quarantine(session_id, &src, None).unwrap();

        let stored = q_root
            .join(session_id.to_string())
            .join(&manifest.quarantine_id)
            .join(&manifest.stored_name);
        fs::write(&stored, b"corrupted").unwrap();

        assert!(mgr.restore(session_id, &manifest.quarantine_id).is_err());
        assert!(!src.exists());
    }

    #[test]
    fn blocks_quarantine_when_volume_free_space_guard_trips() {
        let dir = tempdir().unwrap();
        let mgr = QuarantineManager::new(dir.path().join("q"), DEFAULT_RETENTION_DAYS);
        let src = dir.path().join("big.cache");
        fs::write(&src, b"1234").unwrap();
        let err = mgr
            .quarantine(Uuid::new_v4(), &src, Some(1024))
            .unwrap_err();
        assert!(matches!(err, DrydockError::PolicyDenied(_)));
        assert!(src.exists());
    }

    #[test]
    fn purges_only_expired_manifests() {
        let dir = tempdir().unwrap();
        let mgr = QuarantineManager::new(dir.path().join("q"), 1);
        let src = dir.path().join("old.cache");
        fs::write(&src, b"old").unwrap();
        let manifest = mgr.quarantine(Uuid::new_v4(), &src, None).unwrap();

        assert_eq!(mgr.purge_expired(manifest.expires_at).unwrap(), 0);
        assert_eq!(
            mgr.purge_expired(manifest.expires_at + Duration::seconds(1))
                .unwrap(),
            1
        );
        assert!(mgr.list().unwrap().is_empty());
    }
}
