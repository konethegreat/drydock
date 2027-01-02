//! Bounded, read-only drill-down query helpers exposed to AI agents.
//!
//! All functions enforce hard item caps so raw full-drive listings never leave the device.

use crate::arena::{ArenaTree, NodeId};
use crate::walker::ScanOutput;
use drydock_core::{BloatCategory, BloatMatch, DirectorySummary, ScanSummary};
use std::path::Path;

/// Hard upper bound on items returned by any drill-down query.
pub const MAX_DRILLDOWN_ITEMS: usize = 50;

/// Returns a bounded copy of `output.summary` safe to pass to an LLM prompt.
pub fn get_storage_overview(output: &ScanOutput, top_n: usize) -> ScanSummary {
    let cap = top_n.clamp(1, MAX_DRILLDOWN_ITEMS);
    let mut summary = output.summary.clone();
    summary.top_directories.truncate(cap);
    summary.bloat_matches.truncate(cap);
    summary
}

/// Finds a node inside `tree` matching `target_path` (case-insensitive on Windows separators).
fn find_node_by_path(tree: &ArenaTree, target_path: &Path) -> Option<NodeId> {
    let target_norm = normalize_path_str(target_path);
    let root_norm = normalize_path_str(tree.root_path());
    if target_norm == root_norm {
        return Some(tree.root());
    }
    let rel = target_path.strip_prefix(tree.root_path()).ok()?;
    let mut current = tree.root();
    for component in rel.components() {
        let wanted = component.as_os_str().to_string_lossy().to_ascii_lowercase();
        let next = tree
            .children_of(current)
            .into_iter()
            .find(|&cid| tree.name_of(cid).to_ascii_lowercase() == wanted)?;
        current = next;
    }
    Some(current)
}

fn normalize_path_str(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// Inspects direct children of `target_path` inside a completed scan, capped at `limit`.
///
/// Returns `None` when `target_path` is not present inside `output.tree`.
pub fn inspect_directory(
    output: &ScanOutput,
    target_path: &Path,
    limit: usize,
) -> Option<Vec<DirectorySummary>> {
    let node_id = find_node_by_path(&output.tree, target_path)?;
    let cap = limit.clamp(1, MAX_DRILLDOWN_ITEMS);
    Some(output.tree.top_children(node_id, cap))
}

/// Filters locally matched bloat candidates by optional category, minimum size, and cap.
pub fn find_known_caches(
    output: &ScanOutput,
    category: Option<BloatCategory>,
    min_bytes: u64,
    only_safe_to_quarantine: bool,
    limit: usize,
) -> Vec<BloatMatch> {
    let cap = limit.clamp(1, MAX_DRILLDOWN_ITEMS);
    output
        .summary
        .bloat_matches
        .iter()
        .filter(|m| category.map(|c| m.category == c).unwrap_or(true))
        .filter(|m| m.bytes >= min_bytes)
        .filter(|m| !only_safe_to_quarantine || m.safe_to_quarantine)
        .take(cap)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bloat::BloatRegistry;
    use crate::walker::{scan_directory, ScanOptions};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn overview_and_inspect_respect_hard_caps() {
        let dir = tempdir().unwrap();
        for i in 0..65 {
            let sub = dir.path().join(format!("dir_{i:02}"));
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("data.bin"), vec![0u8; 16 + i]).unwrap();
        }

        let output = scan_directory(
            dir.path(),
            &ScanOptions {
                top_dir_limit: 100,
                ..ScanOptions::default()
            },
            &BloatRegistry::default(),
        )
        .unwrap();

        let overview = get_storage_overview(&output, 500);
        assert!(overview.top_directories.len() <= MAX_DRILLDOWN_ITEMS);

        let inspected = inspect_directory(&output, dir.path(), 5).unwrap();
        assert_eq!(inspected.len(), 5);
        assert!(inspected[0].bytes >= inspected[4].bytes);

        assert!(inspect_directory(&output, &dir.path().join("missing"), 5).is_none());
    }

    #[test]
    fn find_known_caches_filters_category_safety_and_size() {
        let dir = tempdir().unwrap();
        let nm = dir.path().join("app").join("node_modules");
        fs::create_dir_all(&nm).unwrap();
        fs::write(nm.join("a.js"), vec![1u8; 2_000]).unwrap();
        fs::write(dir.path().join("disk.vhdx"), vec![2u8; 4_000]).unwrap();

        let output = scan_directory(
            dir.path(),
            &ScanOptions::default(),
            &BloatRegistry::default(),
        )
        .unwrap();

        let safe_only = find_known_caches(&output, None, 1_000, true, 10);
        assert_eq!(safe_only.len(), 1);
        assert_eq!(safe_only[0].rule_id, "node_modules");

        let images = find_known_caches(
            &output,
            Some(BloatCategory::ContainerOrWslImage),
            0,
            false,
            10,
        );
        assert_eq!(images.len(), 1);
        assert!(!images[0].safe_to_quarantine);

        let none_big = find_known_caches(&output, None, 100_000, false, 10);
        assert!(none_big.is_empty());
    }
}
