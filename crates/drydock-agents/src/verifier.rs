//! Post-action Verifier checking system health and triggering rollback on regression.

use drydock_core::{DiagnosticReport, VerificationCheck, VerificationResult};

/// Maximum acceptable RAM usage jump (as ratio of total RAM) before flagging regression.
pub const MAX_RAM_REGRESSION_RATIO: f64 = 0.25;
/// Maximum acceptable drop in available free disk bytes (10 MiB tolerance for OS noise).
pub const DISK_NOISE_TOLERANCE_BYTES: u64 = 10 * 1024 * 1024;

/// Deterministic post-action health verifier comparing pre- and post-execution diagnostics.
#[derive(Debug, Default)]
pub struct VerifierAgent;

impl VerifierAgent {
    /// Compares `before` and `after` diagnostic reports plus optional expected power GUID.
    pub fn verify(
        &self,
        before: &DiagnosticReport,
        after: &DiagnosticReport,
        expected_power_guid: Option<&str>,
    ) -> VerificationResult {
        let mut checks = Vec::new();
        let mut should_rollback = false;

        // Check 1: RAM pressure must not spike dramatically past critical threshold.
        let ram_delta = after.telemetry.memory_used_ratio() - before.telemetry.memory_used_ratio();
        let ram_ok =
            ram_delta <= MAX_RAM_REGRESSION_RATIO || after.telemetry.memory_used_ratio() < 0.90;
        checks.push(VerificationCheck {
            name: "memory_stability".to_string(),
            passed: ram_ok,
            detail: format!("RAM usage delta: {:+.1}%", ram_delta * 100.0),
        });
        if !ram_ok {
            should_rollback = true;
        }

        // Check 2: Mounted volumes matching by mount_point must not lose significant free space.
        for post_vol in &after.telemetry.volumes {
            if let Some(pre_vol) = before
                .telemetry
                .volumes
                .iter()
                .find(|v| v.mount_point.eq_ignore_ascii_case(&post_vol.mount_point))
            {
                let dropped = pre_vol
                    .available_bytes
                    .saturating_sub(post_vol.available_bytes);
                let disk_ok = dropped <= DISK_NOISE_TOLERANCE_BYTES;
                checks.push(VerificationCheck {
                    name: format!("disk_space_{}", post_vol.mount_point),
                    passed: disk_ok,
                    detail: if disk_ok {
                        "free space stable or increased".to_string()
                    } else {
                        format!("free space dropped by {dropped} bytes")
                    },
                });
                if !disk_ok {
                    should_rollback = true;
                }
            }
        }

        // Check 3: Expected active power-plan GUID if the plan switched power schemes.
        if let Some(expected_guid) = expected_power_guid {
            let active_guid = after
                .power_plans
                .iter()
                .find(|p| p.is_active)
                .map(|p| p.guid.as_str());
            let power_ok = active_guid
                .map(|g| g.eq_ignore_ascii_case(expected_guid))
                .unwrap_or(false);
            checks.push(VerificationCheck {
                name: "active_power_plan".to_string(),
                passed: power_ok,
                detail: format!(
                    "expected {expected_guid}, observed {}",
                    active_guid.unwrap_or("none")
                ),
            });
            if !power_ok {
                should_rollback = true;
            }
        }

        let passed = checks.iter().all(|c| c.passed);
        let summary = if passed {
            "All post-action verification checks passed".to_string()
        } else {
            "Post-action verification detected a regression; rollback recommended".to_string()
        };

        VerificationResult {
            passed,
            should_rollback,
            summary,
            checks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use drydock_core::{GameModeStatus, PowerPlanInfo, SystemTelemetry, VolumeStats};

    fn report(used_mem: u64, free_disk: u64, active_guid: &str) -> DiagnosticReport {
        DiagnosticReport {
            collected_at: Utc::now(),
            telemetry: SystemTelemetry {
                os_name: "Windows".to_string(),
                os_version: "11".to_string(),
                cpu_brand: "Test".to_string(),
                logical_cores: 8,
                cpu_usage_percent: 15.0,
                total_memory_bytes: 1_000,
                used_memory_bytes: used_mem,
                available_memory_bytes: 1_000 - used_mem,
                volumes: vec![VolumeStats {
                    mount_point: "C:\\".to_string(),
                    label: "OS".to_string(),
                    file_system: "NTFS".to_string(),
                    total_bytes: 500_000_000,
                    available_bytes: free_disk,
                }],
            },
            top_processes: vec![],
            startup_entries: vec![],
            power_plans: vec![PowerPlanInfo {
                guid: active_guid.to_string(),
                name: "Plan".to_string(),
                is_active: true,
            }],
            game_mode: GameModeStatus::Enabled,
            bottlenecks: vec![],
        }
    }

    #[test]
    fn passes_when_metrics_improve_and_power_plan_matches() {
        let before = report(500, 100_000_000, "balanced");
        let after = report(450, 120_000_000, "high-perf");
        let res = VerifierAgent.verify(&before, &after, Some("high-perf"));
        assert!(res.passed);
        assert!(!res.should_rollback);
    }

    #[test]
    fn recommends_rollback_on_disk_drop_or_ram_spike() {
        let before = report(600, 200_000_000, "balanced");
        let after = report(950, 150_000_000, "balanced");
        let res = VerifierAgent.verify(&before, &after, None);
        assert!(!res.passed);
        assert!(res.should_rollback);
    }
}
