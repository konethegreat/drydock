//! Storage scan summaries and bloat classification models.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Category assigned to a locally matched bloat candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BloatCategory {
    GpuShaderCache,
    BrowserCache,
    BuildArtifact,
    PythonEnvironment,
    OsTempOrUpdate,
    ContainerOrWslImage,
    OrphanedInstaller,
    PackageManagerCache,
}

/// A single directory or file matched by local bloat signatures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BloatMatch {
    pub path: String,
    pub category: BloatCategory,
    pub rule_id: String,
    pub label: String,
    pub bytes: u64,
    pub file_count: u64,
    pub safe_to_quarantine: bool,
    pub rationale: String,
}

/// Compact summary of one directory entry for drill-down inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DirectorySummary {
    pub path: String,
    pub bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub is_dir: bool,
}

/// Counts of non-fatal traversal errors encountered during a scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScanErrorCount {
    pub permission_denied: u64,
    pub not_found: u64,
    pub other: u64,
}

impl ScanErrorCount {
    /// Total number of skipped or unreadable entries.
    pub fn total(&self) -> u64 {
        self.permission_denied + self.not_found + self.other
    }
}

/// Free and total capacity reported for a mounted volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VolumeStats {
    pub mount_point: String,
    pub label: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

impl VolumeStats {
    /// Used bytes clamped against inconsistent OS values.
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.available_bytes)
    }

    /// Fraction of free capacity remaining in `[0.0, 1.0]`.
    pub fn free_ratio(&self) -> f64 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.available_bytes as f64) / (self.total_bytes as f64)
    }
}

/// Top-level bounded summary produced by `drydock-scanner`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScanSummary {
    pub root_path: String,
    pub scanned_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub top_directories: Vec<DirectorySummary>,
    pub bloat_matches: Vec<BloatMatch>,
    pub errors: ScanErrorCount,
    pub skipped_symlinks: u64,
    pub deduplicated_hardlinks: u64,
}

impl ScanSummary {
    /// Sum of bytes across all matched bloat items marked safe to quarantine.
    pub fn reclaimable_bytes(&self) -> u64 {
        self.bloat_matches
            .iter()
            .filter(|m| m.safe_to_quarantine)
            .map(|m| m.bytes)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_stats_computes_used_and_free_ratio() {
        let stats = VolumeStats {
            mount_point: "C:\\".to_string(),
            label: "OS".to_string(),
            file_system: "NTFS".to_string(),
            total_bytes: 1_000,
            available_bytes: 250,
        };
        assert_eq!(stats.used_bytes(), 750);
        assert!((stats.free_ratio() - 0.25).abs() < 1e-9);
    }

    #[test]
    fn volume_stats_handles_zero_total_bytes() {
        let stats = VolumeStats {
            mount_point: "Z:\\".to_string(),
            label: "Empty".to_string(),
            file_system: "unknown".to_string(),
            total_bytes: 0,
            available_bytes: 0,
        };
        assert_eq!(stats.free_ratio(), 0.0);
    }

    #[test]
    fn scan_summary_counts_only_safe_reclaimable_bytes() {
        let summary = ScanSummary {
            root_path: "D:\\".to_string(),
            scanned_at: DateTime::from_timestamp(1_767_000_000, 0).unwrap(),
            duration_ms: 42,
            total_bytes: 10_000,
            file_count: 100,
            dir_count: 20,
            top_directories: vec![],
            bloat_matches: vec![
                BloatMatch {
                    path: "D:\\a\\target".to_string(),
                    category: BloatCategory::BuildArtifact,
                    rule_id: "cargo_target".to_string(),
                    label: "Cargo target".to_string(),
                    bytes: 3_000,
                    file_count: 50,
                    safe_to_quarantine: true,
                    rationale: "Rebuilt by cargo".to_string(),
                },
                BloatMatch {
                    path: "D:\\wsl\\ext4.vhdx".to_string(),
                    category: BloatCategory::ContainerOrWslImage,
                    rule_id: "wsl_vhdx".to_string(),
                    label: "WSL disk image".to_string(),
                    bytes: 5_000,
                    file_count: 1,
                    safe_to_quarantine: false,
                    rationale: "Requires compaction, never deletion".to_string(),
                },
            ],
            errors: ScanErrorCount {
                permission_denied: 2,
                not_found: 1,
                other: 0,
            },
            skipped_symlinks: 3,
            deduplicated_hardlinks: 4,
        };
        assert_eq!(summary.reclaimable_bytes(), 3_000);
        assert_eq!(summary.errors.total(), 3);
        let json = serde_json::to_string(&summary).unwrap();
        let parsed: ScanSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, summary);
    }
}
