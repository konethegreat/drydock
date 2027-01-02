//! Parallel work-stealing filesystem walker populating `ArenaTree` and bloat matches.

use crate::arena::{ArenaTree, NodeId};
use crate::bloat::BloatRegistry;
use chrono::Utc;
use drydock_core::{BloatMatch, DrydockError, DrydockResult, ScanErrorCount, ScanSummary};
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Options controlling a local directory scan.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Maximum number of top child entries kept in `ScanSummary::top_directories`.
    pub top_dir_limit: usize,
    /// Maximum number of bloat matches kept in `ScanSummary::bloat_matches`.
    pub max_bloat_matches: usize,
    /// Minimum size in bytes for a bloat match to be reported.
    pub min_bloat_bytes: u64,
    /// Optional traversal depth cap (`None` scans all reachable descendants).
    pub max_depth: Option<usize>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            top_dir_limit: 25,
            max_bloat_matches: 100,
            min_bloat_bytes: 0,
            max_depth: None,
        }
    }
}

/// Complete output of a scan: full in-memory arena tree plus bounded AI-safe summary.
#[derive(Debug)]
pub struct ScanOutput {
    pub tree: ArenaTree,
    pub summary: ScanSummary,
}

#[derive(Debug)]
struct FileEntry {
    name: String,
    len: u64,
    hardlink_key: Option<(u64, u64)>,
}

#[derive(Debug, Default)]
struct DirBatch {
    files: Vec<FileEntry>,
    subdirs: Vec<(String, PathBuf)>,
    errors: ScanErrorCount,
    skipped_symlinks: u64,
    has_cargo_toml: bool,
}

fn record_io_error(errors: &mut ScanErrorCount, err: &std::io::Error) {
    match err.kind() {
        ErrorKind::PermissionDenied => errors.permission_denied += 1,
        ErrorKind::NotFound => errors.not_found += 1,
        _ => errors.other += 1,
    }
}

#[cfg(unix)]
fn hardlink_key(meta: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    if meta.nlink() > 1 {
        Some((meta.dev(), meta.ino()))
    } else {
        None
    }
}

#[cfg(not(unix))]
fn hardlink_key(_meta: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

fn read_dir_batch(path: &Path) -> DirBatch {
    let mut batch = DirBatch::default();
    let entries = match fs::read_dir(path) {
        Ok(it) => it,
        Err(err) => {
            record_io_error(&mut batch.errors, &err);
            return batch;
        }
    };

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                record_io_error(&mut batch.errors, &err);
                continue;
            }
        };
        let entry_path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.eq_ignore_ascii_case("Cargo.toml") {
            batch.has_cargo_toml = true;
        }
        let meta = match fs::symlink_metadata(&entry_path) {
            Ok(m) => m,
            Err(err) => {
                record_io_error(&mut batch.errors, &err);
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            batch.skipped_symlinks += 1;
            continue;
        }
        if meta.is_dir() {
            batch.subdirs.push((file_name, entry_path));
        } else if meta.is_file() {
            batch.files.push(FileEntry {
                name: file_name,
                len: meta.len(),
                hardlink_key: hardlink_key(&meta),
            });
        }
    }
    batch
}

/// Scans `root` level-by-level in parallel, builds an `ArenaTree`, and matches bloat signatures.
pub fn scan_directory(
    root: &Path,
    options: &ScanOptions,
    registry: &BloatRegistry,
) -> DrydockResult<ScanOutput> {
    if !root.exists() {
        return Err(DrydockError::NotFound(format!(
            "scan root does not exist: {}",
            root.display()
        )));
    }
    if !root.is_dir() {
        return Err(DrydockError::InvalidInput(format!(
            "scan root is not a directory: {}",
            root.display()
        )));
    }

    let started = Instant::now();
    let mut tree = ArenaTree::new(root);
    let mut errors = ScanErrorCount::default();
    let mut skipped_symlinks = 0u64;
    let mut deduplicated_hardlinks = 0u64;
    let mut seen_hardlinks: HashSet<(u64, u64)> = HashSet::new();
    let mut dir_has_cargo: Vec<(NodeId, bool)> = Vec::new();
    let mut file_bloat_candidates: Vec<(NodeId, BloatMatch)> = Vec::new();

    let mut frontier: Vec<(NodeId, PathBuf, usize)> = vec![(tree.root(), root.to_path_buf(), 0)];

    while !frontier.is_empty() {
        let batches: Vec<(NodeId, usize, DirBatch)> = frontier
            .par_iter()
            .map(|(node_id, path, depth)| (*node_id, *depth, read_dir_batch(path)))
            .collect();

        let mut next_frontier = Vec::new();
        for (parent_id, depth, batch) in batches {
            errors.permission_denied += batch.errors.permission_denied;
            errors.not_found += batch.errors.not_found;
            errors.other += batch.errors.other;
            skipped_symlinks += batch.skipped_symlinks;
            dir_has_cargo.push((parent_id, batch.has_cargo_toml));

            for entry in batch.files {
                let effective_len = if let Some(key) = entry.hardlink_key {
                    if !seen_hardlinks.insert(key) {
                        deduplicated_hardlinks += 1;
                        0
                    } else {
                        entry.len
                    }
                } else {
                    entry.len
                };
                let fid = tree.add_child(parent_id, &entry.name, false, effective_len);
                let full_path = tree.path_of(fid);
                if let Some(rule) = registry.match_path(&full_path, false, None) {
                    if effective_len >= options.min_bloat_bytes {
                        file_bloat_candidates.push((
                            fid,
                            BloatMatch {
                                path: full_path.to_string_lossy().into_owned(),
                                category: rule.category,
                                rule_id: rule.id.to_string(),
                                label: rule.label.to_string(),
                                bytes: effective_len,
                                file_count: 1,
                                safe_to_quarantine: rule.safe_to_quarantine,
                                rationale: rule.rationale.to_string(),
                            },
                        ));
                    }
                }
            }

            let descend = options.max_depth.map(|max| depth < max).unwrap_or(true);
            for (name, sub_path) in batch.subdirs {
                let sid = tree.add_child(parent_id, &name, true, 0);
                if descend {
                    next_frontier.push((sid, sub_path, depth + 1));
                }
            }
        }
        frontier = next_frontier;
    }

    tree.rollup_sizes();

    let mut bloat_matches: Vec<BloatMatch> =
        file_bloat_candidates.into_iter().map(|(_, m)| m).collect();

    for (node_id, has_cargo_toml) in dir_has_cargo {
        for child_id in tree.children_of(node_id) {
            let Some(child) = tree.node(child_id) else {
                continue;
            };
            if !child.is_dir {
                continue;
            }
            let child_bytes = child.subtree_bytes;
            let child_files = child.file_count;
            let full_path = tree.path_of(child_id);
            if let Some(rule) = registry.match_path(&full_path, true, Some(has_cargo_toml)) {
                if child_bytes >= options.min_bloat_bytes {
                    bloat_matches.push(BloatMatch {
                        path: full_path.to_string_lossy().into_owned(),
                        category: rule.category,
                        rule_id: rule.id.to_string(),
                        label: rule.label.to_string(),
                        bytes: child_bytes,
                        file_count: child_files,
                        safe_to_quarantine: rule.safe_to_quarantine,
                        rationale: rule.rationale.to_string(),
                    });
                }
            }
        }
    }

    bloat_matches.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    bloat_matches.truncate(options.max_bloat_matches);

    let root_summary = tree
        .summary_of(tree.root())
        .expect("root node must always exist");

    let summary = ScanSummary {
        root_path: root.to_string_lossy().into_owned(),
        scanned_at: Utc::now(),
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        total_bytes: root_summary.bytes,
        file_count: root_summary.file_count,
        dir_count: root_summary.dir_count,
        top_directories: tree.top_children(tree.root(), options.top_dir_limit),
        bloat_matches,
        errors,
        skipped_symlinks,
        deduplicated_hardlinks,
    };

    Ok(ScanOutput { tree, summary })
}

#[cfg(test)]
mod tests {
    use super::*;
    use drydock_core::BloatCategory;
    use tempfile::tempdir;

    #[test]
    fn scans_nested_fixture_and_detects_bloat() {
        let dir = tempdir().unwrap();
        let root = dir.path();

        let rust_proj = root.join("rust_app");
        let cargo_target = rust_proj.join("target");
        fs::create_dir_all(&cargo_target).unwrap();
        fs::write(rust_proj.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
        fs::write(cargo_target.join("artifact.bin"), vec![1u8; 4_096]).unwrap();

        let plain = root.join("notes");
        let plain_target = plain.join("target");
        fs::create_dir_all(&plain_target).unwrap();
        fs::write(plain_target.join("draft.txt"), vec![2u8; 512]).unwrap();

        let web_nm = root.join("webapp").join("node_modules");
        fs::create_dir_all(&web_nm).unwrap();
        fs::write(web_nm.join("pkg.js"), vec![3u8; 2_048]).unwrap();

        let vhdx = root.join("ext4.vhdx");
        fs::write(&vhdx, vec![4u8; 1_024]).unwrap();

        let output =
            scan_directory(root, &ScanOptions::default(), &BloatRegistry::default()).unwrap();

        assert_eq!(output.summary.file_count, 5);
        assert!(output.summary.total_bytes >= 4_096 + 512 + 2_048 + 1_024);
        assert_eq!(output.summary.errors.total(), 0);

        let ids: Vec<&str> = output
            .summary
            .bloat_matches
            .iter()
            .map(|m| m.rule_id.as_str())
            .collect();
        assert!(ids.contains(&"cargo_target"));
        assert!(ids.contains(&"node_modules"));
        assert!(ids.contains(&"wsl_or_docker_vhdx"));
        assert_eq!(
            output
                .summary
                .bloat_matches
                .iter()
                .filter(|m| m.rule_id == "cargo_target")
                .count(),
            1,
            "plain notes/target without Cargo.toml must not match"
        );
        let vhdx_match = output
            .summary
            .bloat_matches
            .iter()
            .find(|m| m.category == BloatCategory::ContainerOrWslImage)
            .unwrap();
        assert!(!vhdx_match.safe_to_quarantine);
    }

    #[test]
    fn errors_cleanly_for_missing_or_file_root() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("does-not-exist");
        assert!(
            scan_directory(&missing, &ScanOptions::default(), &BloatRegistry::default()).is_err()
        );

        let file = dir.path().join("single.txt");
        fs::write(&file, "hi").unwrap();
        assert!(scan_directory(&file, &ScanOptions::default(), &BloatRegistry::default()).is_err());
    }

    #[test]
    fn respects_max_depth_and_min_bloat_bytes() {
        let dir = tempdir().unwrap();
        let deep = dir.path().join("a").join("b").join("node_modules");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("small.js"), vec![0u8; 64]).unwrap();

        let opts = ScanOptions {
            max_depth: Some(1),
            min_bloat_bytes: 1_024,
            ..ScanOptions::default()
        };
        let out = scan_directory(dir.path(), &opts, &BloatRegistry::default()).unwrap();
        assert_eq!(out.summary.file_count, 0);
        assert!(out.summary.bloat_matches.is_empty());
    }
}
