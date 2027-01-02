//! Deterministic Policy Gate enforcing non-bypassable safety invariants.

pub mod paths;
pub mod script_linter;

pub use paths::{check_path_allowed, normalize_for_match, resolve_canonical_path, PathRejection};
pub use script_linter::{lint_custom_script, ScriptViolation};

use drydock_core::{ActionKind, ActionPlan, ActionStep, PolicyDecision, PolicyViolation, RiskTier};
use std::path::PathBuf;

/// Compiled Rust Policy Gate that validates every `ActionPlan` before execution.
#[derive(Debug, Clone, Default)]
pub struct PolicyGate {
    /// Additional protected directories (such as active journal DB and quarantine roots).
    protected_roots: Vec<PathBuf>,
    /// Whether opt-in Tier 3 custom scripts are enabled by the user.
    allow_tier3_scripts: bool,
}

impl PolicyGate {
    /// Creates a Policy Gate protecting the provided internal directories.
    pub fn new(protected_roots: Vec<PathBuf>, allow_tier3_scripts: bool) -> Self {
        Self {
            protected_roots,
            allow_tier3_scripts,
        }
    }

    /// Evaluates a single `ActionStep`, returning its effective tier and any violations.
    pub fn evaluate_step(
        &self,
        step: &ActionStep,
    ) -> (RiskTier, Vec<PolicyViolation>, Vec<String>) {
        let mut violations = Vec::new();
        let mut warnings = Vec::new();
        let min_tier = step.action.minimum_risk_tier();
        let effective_tier = step.requested_tier.upgrade_to(min_tier);

        if step.requested_tier < min_tier {
            warnings.push(format!(
                "Step '{}' requested {} but was upgraded to {}",
                step.id, step.requested_tier, effective_tier
            ));
        }

        if effective_tier.is_mutating() && step.rollback_description.trim().is_empty() {
            violations.push(PolicyViolation {
                step_id: Some(step.id.clone()),
                code: "missing_rollback_description".to_string(),
                message: "Every mutating action must specify how it is reverted".to_string(),
            });
        }

        match &step.action {
            ActionKind::QuarantinePath { path } | ActionKind::RecyclePath { path } => {
                if let Err(rej) = check_path_allowed(path, &self.protected_roots) {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: rej.code.to_string(),
                        message: rej.message,
                    });
                }
            }
            ActionKind::SwitchPowerPlan { target_guid, .. } => {
                if !looks_like_guid(target_guid) {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: "invalid_power_guid".to_string(),
                        message: format!("Power plan GUID is malformed: {target_guid}"),
                    });
                }
            }
            ActionKind::SetProcessPriority { pid, priority } => {
                let allowed = ["low", "below_normal", "normal", "above_normal", "high"];
                if *pid <= 4 {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: "protected_pid".to_string(),
                        message: format!("Refusing to change priority of system PID {pid}"),
                    });
                }
                if !allowed.contains(&priority.to_ascii_lowercase().as_str()) {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: "invalid_priority".to_string(),
                        message: format!("Priority '{priority}' is not permitted"),
                    });
                }
            }
            ActionKind::SetServiceState { service_name, .. } => {
                let blocked_services = [
                    "windefend",
                    "mpssvc",
                    "eventlog",
                    "rpcss",
                    "lsass",
                    "wininit",
                    "csrss",
                ];
                if blocked_services.contains(&service_name.to_ascii_lowercase().as_str()) {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: "protected_service".to_string(),
                        message: format!("Refusing to alter critical OS service '{service_name}'"),
                    });
                }
            }
            ActionKind::RunCustomScript {
                shell,
                script,
                undo_script,
            } => {
                if !self.allow_tier3_scripts {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: "tier3_disabled".to_string(),
                        message: "Tier 3 custom scripts are disabled in policy".to_string(),
                    });
                }
                for sv in lint_custom_script(shell, script, undo_script) {
                    violations.push(PolicyViolation {
                        step_id: Some(step.id.clone()),
                        code: sv.rule_id.to_string(),
                        message: sv.message,
                    });
                }
            }
            ActionKind::SetGameMode { .. }
            | ActionKind::SetStartupEntry { .. }
            | ActionKind::CreateRestorePoint { .. } => {}
        }

        (effective_tier, violations, warnings)
    }

    /// Evaluates an entire `ActionPlan` and binds the decision to its deterministic fingerprint.
    pub fn evaluate_plan(&self, plan: &ActionPlan) -> PolicyDecision {
        let mut effective_tier = RiskTier::Tier0ReadOnly;
        let mut violations = Vec::new();
        let mut warnings = Vec::new();

        for step in &plan.steps {
            let (step_tier, step_violations, step_warnings) = self.evaluate_step(step);
            effective_tier = effective_tier.upgrade_to(step_tier);
            violations.extend(step_violations);
            warnings.extend(step_warnings);
        }

        let has_restore_point_step = plan
            .steps
            .iter()
            .any(|s| matches!(s.action, ActionKind::CreateRestorePoint { .. }));

        let requires_restore_point = effective_tier.requires_restore_point();
        if requires_restore_point && !has_restore_point_step {
            warnings.push(
                "Plan includes Tier 2+ actions without an explicit CreateRestorePoint step"
                    .to_string(),
            );
        }

        let plan_fingerprint = plan.fingerprint().unwrap_or_default();
        if plan_fingerprint.is_empty() {
            violations.push(PolicyViolation {
                step_id: None,
                code: "fingerprint_failed".to_string(),
                message: "Could not compute deterministic plan fingerprint".to_string(),
            });
        }

        PolicyDecision {
            allowed: violations.is_empty(),
            effective_tier,
            plan_fingerprint,
            requires_restore_point,
            violations,
            warnings,
        }
    }

    /// Verifies that a user-approved fingerprint still matches the plan being executed.
    pub fn verify_approval_fingerprint(
        &self,
        plan: &ActionPlan,
        approved_fingerprint: &str,
    ) -> bool {
        plan.fingerprint()
            .map(|fp| fp == approved_fingerprint)
            .unwrap_or(false)
    }
}

fn looks_like_guid(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.len() != 36 {
        return false;
    }
    for (i, ch) in trimmed.chars().enumerate() {
        let is_dash = matches!(i, 8 | 13 | 18 | 23);
        if is_dash {
            if ch != '-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use tempfile::tempdir;
    use uuid::Uuid;

    fn plan_with(steps: Vec<ActionStep>) -> ActionPlan {
        ActionPlan {
            plan_id: Uuid::nil(),
            goal: "Test plan".to_string(),
            summary: "Summary".to_string(),
            created_at: Utc::now(),
            steps,
            watchdog_executable: None,
        }
    }

    #[test]
    fn upgrades_understated_tier_and_binds_fingerprint() {
        let dir = tempdir().unwrap();
        let cache = dir.path().join("node_modules");
        std::fs::create_dir_all(&cache).unwrap();

        let plan = plan_with(vec![ActionStep {
            id: "s1".to_string(),
            title: "Quarantine cache".to_string(),
            rationale: "Regenerable".to_string(),
            requested_tier: RiskTier::Tier0ReadOnly,
            action: ActionKind::QuarantinePath {
                path: cache.to_string_lossy().into_owned(),
            },
            estimated_bytes_reclaimed: 100,
            rollback_description: "Restore from quarantine".to_string(),
        }]);

        let gate = PolicyGate::default();
        let decision = gate.evaluate_plan(&plan);
        assert!(decision.allowed);
        assert_eq!(decision.effective_tier, RiskTier::Tier1SafeReversible);
        assert!(!decision.warnings.is_empty());
        assert!(gate.verify_approval_fingerprint(&plan, &decision.plan_fingerprint));
        assert!(!gate.verify_approval_fingerprint(&plan, "tampered"));
    }

    #[test]
    fn blocks_protected_service_system_pid_and_missing_rollback() {
        let plan = plan_with(vec![
            ActionStep {
                id: "svc".to_string(),
                title: "Stop Defender".to_string(),
                rationale: "Free RAM".to_string(),
                requested_tier: RiskTier::Tier2ElevatedSystem,
                action: ActionKind::SetServiceState {
                    service_name: "WinDefend".to_string(),
                    running: false,
                },
                estimated_bytes_reclaimed: 0,
                rollback_description: String::new(),
            },
            ActionStep {
                id: "pid".to_string(),
                title: "Lower System PID".to_string(),
                rationale: "Bad tweak".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::SetProcessPriority {
                    pid: 4,
                    priority: "realtime".to_string(),
                },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore".to_string(),
            },
        ]);

        let decision = PolicyGate::default().evaluate_plan(&plan);
        assert!(!decision.allowed);
        let codes: Vec<&str> = decision
            .violations
            .iter()
            .map(|v| v.code.as_str())
            .collect();
        assert!(codes.contains(&"protected_service"));
        assert!(codes.contains(&"missing_rollback_description"));
        assert!(codes.contains(&"protected_pid"));
        assert!(codes.contains(&"invalid_priority"));
    }

    #[test]
    fn blocks_tier3_when_disabled_and_allows_safe_script_when_enabled() {
        let plan = plan_with(vec![ActionStep {
            id: "script".to_string(),
            title: "Power plan script".to_string(),
            rationale: "Gaming mode".to_string(),
            requested_tier: RiskTier::Tier3GuardedScript,
            action: ActionKind::RunCustomScript {
                shell: "pwsh".to_string(),
                script: "powercfg /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".to_string(),
                undo_script: "powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            },
            estimated_bytes_reclaimed: 0,
            rollback_description: "Restore Balanced plan".to_string(),
        }]);

        let disabled = PolicyGate::new(vec![], false).evaluate_plan(&plan);
        assert!(!disabled.allowed);
        assert!(disabled
            .violations
            .iter()
            .any(|v| v.code == "tier3_disabled"));

        let enabled = PolicyGate::new(vec![], true).evaluate_plan(&plan);
        assert!(enabled.allowed);
        assert!(enabled.requires_restore_point);
    }

    #[test]
    fn validates_power_plan_guids() {
        let bad = plan_with(vec![ActionStep {
            id: "p1".to_string(),
            title: "Switch power".to_string(),
            rationale: "Bad guid".to_string(),
            requested_tier: RiskTier::Tier1SafeReversible,
            action: ActionKind::SwitchPowerPlan {
                target_guid: "not-a-guid && calc".to_string(),
                target_name: "Evil".to_string(),
            },
            estimated_bytes_reclaimed: 0,
            rollback_description: "Restore".to_string(),
        }]);
        let decision = PolicyGate::default().evaluate_plan(&bad);
        assert!(!decision.allowed);
        assert!(decision
            .violations
            .iter()
            .any(|v| v.code == "invalid_power_guid"));
    }
}
