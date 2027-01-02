//! Declarative builders for reversible Performance Modes.

use chrono::Utc;
use drydock_core::{ActionKind, ActionPlan, ActionStep, PerformanceModeKind, RiskTier};
use uuid::Uuid;

/// Standard Windows High Performance scheme GUID.
pub const WINDOWS_HIGH_PERF_GUID: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
/// Standard Windows Balanced scheme GUID.
pub const WINDOWS_BALANCED_GUID: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
/// Standard Windows Power Saver scheme GUID.
pub const WINDOWS_POWER_SAVER_GUID: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

/// Builds a reversible Gaming Mode plan targeting an optional game executable for watchdog revert.
pub fn build_gaming_mode_plan(watchdog_executable: Option<&str>) -> ActionPlan {
    let target_label = watchdog_executable.unwrap_or("active gaming session");
    ActionPlan {
        plan_id: Uuid::new_v4(),
        goal: format!("Enable reversible Gaming Mode for {target_label}"),
        summary: "Switch to High Performance power plan and enable Windows Game Mode; revert automatically when the target exits.".to_string(),
        created_at: Utc::now(),
        steps: vec![
            ActionStep {
                id: "gaming-power".to_string(),
                title: "Activate High Performance power plan".to_string(),
                rationale: "Reduce CPU frequency scaling stalls during gameplay.".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::SwitchPowerPlan {
                    target_guid: WINDOWS_HIGH_PERF_GUID.to_string(),
                    target_name: "High performance".to_string(),
                },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore previously active power-plan GUID from rollback journal.".to_string(),
            },
            ActionStep {
                id: "gaming-mode".to_string(),
                title: "Enable Windows Game Mode".to_string(),
                rationale: "Prioritize foreground game scheduling and suppress update restarts.".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::SetGameMode { enabled: true },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore previous AutoGameModeEnabled registry value.".to_string(),
            },
        ],
        watchdog_executable: watchdog_executable.map(str::to_string),
    }
}

/// Builds a safe Dev Cleanup plan quarantining verified build-artifact paths.
pub fn build_dev_cleanup_plan(cache_paths: &[(String, u64)]) -> ActionPlan {
    let steps = cache_paths
        .iter()
        .enumerate()
        .map(|(i, (path, bytes))| ActionStep {
            id: format!("dev-cache-{}", i + 1),
            title: format!("Quarantine {path}"),
            rationale: "Verified regenerable developer build output or package cache.".to_string(),
            requested_tier: RiskTier::Tier1SafeReversible,
            action: ActionKind::QuarantinePath { path: path.clone() },
            estimated_bytes_reclaimed: *bytes,
            rollback_description: "Restore original directory from .drydock-quarantine manifest."
                .to_string(),
        })
        .collect();

    ActionPlan {
        plan_id: Uuid::new_v4(),
        goal: "Reclaim disk space from verified developer caches".to_string(),
        summary:
            "Move selected build artifacts to timed quarantine with SHA-256 restore manifests."
                .to_string(),
        created_at: Utc::now(),
        steps,
        watchdog_executable: None,
    }
}

/// Builds a reversible Battery Saver plan.
pub fn build_battery_saver_plan() -> ActionPlan {
    ActionPlan {
        plan_id: Uuid::new_v4(),
        goal: "Enable reversible Battery Saver profile".to_string(),
        summary: "Switch active power plan to Power Saver until manually reverted.".to_string(),
        created_at: Utc::now(),
        steps: vec![ActionStep {
            id: "battery-power".to_string(),
            title: "Activate Power Saver power plan".to_string(),
            rationale: "Lower idle power draw when unplugged.".to_string(),
            requested_tier: RiskTier::Tier1SafeReversible,
            action: ActionKind::SwitchPowerPlan {
                target_guid: WINDOWS_POWER_SAVER_GUID.to_string(),
                target_name: "Power saver".to_string(),
            },
            estimated_bytes_reclaimed: 0,
            rollback_description:
                "Restore previously active power-plan GUID from rollback journal.".to_string(),
        }],
        watchdog_executable: None,
    }
}

/// Dispatches to the matching declarative mode builder.
pub fn build_mode_plan(
    mode: PerformanceModeKind,
    watchdog_executable: Option<&str>,
    cache_paths: &[(String, u64)],
) -> ActionPlan {
    match mode {
        PerformanceModeKind::Gaming => build_gaming_mode_plan(watchdog_executable),
        PerformanceModeKind::DevCleanup => build_dev_cleanup_plan(cache_paths),
        PerformanceModeKind::BatterySaver => build_battery_saver_plan(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::PolicyGate;
    use tempfile::tempdir;

    #[test]
    fn all_generated_mode_plans_pass_policy_gate() {
        let dir = tempdir().unwrap();
        let cache = dir.path().join("node_modules");
        std::fs::create_dir_all(&cache).unwrap();

        let gate = PolicyGate::default();
        let gaming = build_mode_plan(PerformanceModeKind::Gaming, Some("cod.exe"), &[]);
        assert!(gate.evaluate_plan(&gaming).allowed);
        assert_eq!(gaming.watchdog_executable.as_deref(), Some("cod.exe"));

        let dev = build_mode_plan(
            PerformanceModeKind::DevCleanup,
            None,
            &[(cache.to_string_lossy().into_owned(), 4_096)],
        );
        assert!(gate.evaluate_plan(&dev).allowed);
        assert_eq!(dev.total_estimated_bytes(), 4_096);

        let battery = build_mode_plan(PerformanceModeKind::BatterySaver, None, &[]);
        assert!(gate.evaluate_plan(&battery).allowed);
    }

    #[test]
    fn dev_cleanup_rejects_protected_path_via_policy_gate() {
        let dev = build_dev_cleanup_plan(&[(r"C:\Windows\System32".to_string(), 999)]);
        assert!(!PolicyGate::default().evaluate_plan(&dev).allowed);
    }
}
