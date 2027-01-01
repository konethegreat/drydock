//! Action plan, step, and Policy Gate decision models.

use crate::error::DrydockResult;
use crate::risk::RiskTier;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Concrete operation kind evaluated by the deterministic Policy Gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionKind {
    /// Move a file or directory to Drydock's timed quarantine directory.
    QuarantinePath { path: String },
    /// Move a file or directory to the OS Recycle Bin.
    RecyclePath { path: String },
    /// Temporarily switch the active OS power plan to the given GUID.
    SwitchPowerPlan {
        target_guid: String,
        target_name: String,
    },
    /// Toggle Windows Game Mode for the duration of a session.
    SetGameMode { enabled: bool },
    /// Change process priority for a running PID.
    SetProcessPriority { pid: u32, priority: String },
    /// Disable or restore a startup entry.
    SetStartupEntry {
        entry_id: String,
        name: String,
        enabled: bool,
    },
    /// Pause or restore a non-essential OS service.
    SetServiceState { service_name: String, running: bool },
    /// Request creation of an OS restore point before Tier 2 actions.
    CreateRestorePoint { description: String },
    /// Opt-in Tier 3 script accompanied by a mandatory paired undo script.
    RunCustomScript {
        shell: String,
        script: String,
        undo_script: String,
    },
}

impl ActionKind {
    /// Minimum safety tier mandated for this operation kind.
    pub fn minimum_risk_tier(&self) -> RiskTier {
        match self {
            ActionKind::QuarantinePath { .. }
            | ActionKind::RecyclePath { .. }
            | ActionKind::SwitchPowerPlan { .. }
            | ActionKind::SetGameMode { .. }
            | ActionKind::SetProcessPriority { .. } => RiskTier::Tier1SafeReversible,
            ActionKind::SetStartupEntry { .. }
            | ActionKind::SetServiceState { .. }
            | ActionKind::CreateRestorePoint { .. } => RiskTier::Tier2ElevatedSystem,
            ActionKind::RunCustomScript { .. } => RiskTier::Tier3GuardedScript,
        }
    }
}

/// Single step inside an `ActionPlan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActionStep {
    pub id: String,
    pub title: String,
    pub rationale: String,
    pub requested_tier: RiskTier,
    pub action: ActionKind,
    pub estimated_bytes_reclaimed: u64,
    pub rollback_description: String,
}

/// Full plan emitted by the Planner agent or built-in Performance Modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActionPlan {
    pub plan_id: Uuid,
    pub goal: String,
    pub summary: String,
    pub created_at: DateTime<Utc>,
    pub steps: Vec<ActionStep>,
    pub watchdog_executable: Option<String>,
}

impl ActionPlan {
    /// Highest requested tier across all steps (Tier 0 when empty).
    pub fn max_requested_tier(&self) -> RiskTier {
        self.steps
            .iter()
            .map(|s| s.requested_tier.upgrade_to(s.action.minimum_risk_tier()))
            .max()
            .unwrap_or(RiskTier::Tier0ReadOnly)
    }

    /// Total estimated bytes reclaimed across all steps.
    pub fn total_estimated_bytes(&self) -> u64 {
        self.steps.iter().map(|s| s.estimated_bytes_reclaimed).sum()
    }

    /// Computes a deterministic SHA-256 hex fingerprint over the plan contents.
    ///
    /// Used to bind user approval to the exact steps evaluated by the Policy Gate.
    pub fn fingerprint(&self) -> DrydockResult<String> {
        let canonical = serde_json::to_vec(self)?;
        let digest = Sha256::digest(&canonical);
        Ok(hex::encode(digest))
    }
}

/// Specific safety invariant violation emitted by the deterministic Policy Gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PolicyViolation {
    pub step_id: Option<String>,
    pub code: String,
    pub message: String,
}

/// Result of running an `ActionPlan` through the deterministic Policy Gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PolicyDecision {
    pub allowed: bool,
    pub effective_tier: RiskTier,
    pub plan_fingerprint: String,
    pub requires_restore_point: bool,
    pub violations: Vec<PolicyViolation>,
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_plan() -> ActionPlan {
        ActionPlan {
            plan_id: Uuid::nil(),
            goal: "Clear Cargo build cache".to_string(),
            summary: "Quarantine one verified cache folder".to_string(),
            created_at: DateTime::from_timestamp(1_767_000_000, 0).unwrap(),
            steps: vec![ActionStep {
                id: "step-1".to_string(),
                title: "Quarantine target".to_string(),
                rationale: "Regenerable Rust build artifacts".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::QuarantinePath {
                    path: "D:\\proj\\target".to_string(),
                },
                estimated_bytes_reclaimed: 2_048,
                rollback_description: "Restore from quarantine manifest".to_string(),
            }],
            watchdog_executable: None,
        }
    }

    #[test]
    fn fingerprint_is_deterministic_and_sensitive_to_changes() {
        let plan_a = sample_plan();
        let mut plan_b = sample_plan();
        assert_eq!(plan_a.fingerprint().unwrap(), plan_b.fingerprint().unwrap());

        plan_b.steps[0].estimated_bytes_reclaimed = 4_096;
        assert_ne!(plan_a.fingerprint().unwrap(), plan_b.fingerprint().unwrap());
    }

    #[test]
    fn max_tier_respects_action_minimum_even_if_step_understates_tier() {
        let mut plan = sample_plan();
        plan.steps.push(ActionStep {
            id: "step-2".to_string(),
            title: "Run script".to_string(),
            rationale: "Custom tweak".to_string(),
            requested_tier: RiskTier::Tier0ReadOnly,
            action: ActionKind::RunCustomScript {
                shell: "pwsh".to_string(),
                script: "Write-Output 'ok'".to_string(),
                undo_script: "Write-Output 'undo'".to_string(),
            },
            estimated_bytes_reclaimed: 0,
            rollback_description: "Run undo script".to_string(),
        });
        assert_eq!(plan.max_requested_tier(), RiskTier::Tier3GuardedScript);
    }

    #[test]
    fn action_plan_round_trips_json() {
        let plan = sample_plan();
        let json = serde_json::to_string(&plan).unwrap();
        let parsed: ActionPlan = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, plan);
        assert_eq!(parsed.total_estimated_bytes(), 2_048);
    }
}
