//! Read-only Scout agent assembling bounded telemetry and storage snapshots.

use drydock_core::{DiagnosticReport, DrydockResult, ScanSummary};
use drydock_probes::DiagnosticCollector;
use drydock_scanner::{get_storage_overview, scan_directory, BloatRegistry, ScanOptions};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Compact, bounded snapshot safe to pass to Planner and Guardian prompts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoutSnapshot {
    pub scan_summary: Option<ScanSummary>,
    pub diagnostics: DiagnosticReport,
}

/// Read-only agent that gathers local telemetry without mutating OS state.
#[derive(Debug, Default)]
pub struct ScoutAgent {
    pub top_dir_limit: usize,
    pub top_process_limit: usize,
}

impl ScoutAgent {
    /// Creates a Scout agent with bounded output caps.
    pub fn new(top_dir_limit: usize, top_process_limit: usize) -> Self {
        Self {
            top_dir_limit: top_dir_limit.clamp(1, 50),
            top_process_limit: top_process_limit.clamp(1, 50),
        }
    }

    /// Collects live diagnostics and optionally scans `scan_root` with bounded summaries.
    pub fn gather(&self, scan_root: Option<&Path>) -> DrydockResult<ScoutSnapshot> {
        let diagnostics = DiagnosticCollector::new(self.top_process_limit).collect();
        let scan_summary = match scan_root {
            Some(root) => {
                let output =
                    scan_directory(root, &ScanOptions::default(), &BloatRegistry::default())?;
                Some(get_storage_overview(&output, self.top_dir_limit))
            }
            None => None,
        };
        Ok(ScoutSnapshot {
            scan_summary,
            diagnostics,
        })
    }

    /// Builds a snapshot directly from pre-collected reports (useful for tests and replays).
    pub fn from_parts(
        scan_summary: Option<ScanSummary>,
        diagnostics: DiagnosticReport,
    ) -> ScoutSnapshot {
        ScoutSnapshot {
            scan_summary,
            diagnostics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn scout_gathers_bounded_snapshot_from_fixture_directory() {
        let dir = tempdir().unwrap();
        let nm = dir.path().join("demo").join("node_modules");
        std::fs::create_dir_all(&nm).unwrap();
        std::fs::write(nm.join("index.js"), vec![0u8; 512]).unwrap();

        let snap = ScoutAgent::new(5, 5).gather(Some(dir.path())).unwrap();
        let scan = snap.scan_summary.expect("expected scan summary");
        assert!(scan.top_directories.len() <= 5);
        assert!(scan
            .bloat_matches
            .iter()
            .any(|m| m.rule_id == "node_modules"));
        assert!(!snap.diagnostics.top_processes.is_empty());
    }
}
