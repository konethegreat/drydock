//! Multi-agent role, Guardian review verdict, Verifier, and Performance Mode types.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Distinct roles inside Drydock's five-stage execution pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    Scout,
    Planner,
    Guardian,
    Executor,
    Verifier,
}

impl fmt::Display for AgentRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AgentRole::Scout => write!(f, "scout"),
            AgentRole::Planner => write!(f, "planner"),
            AgentRole::Guardian => write!(f, "guardian"),
            AgentRole::Executor => write!(f, "executor"),
            AgentRole::Verifier => write!(f, "verifier"),
        }
    }
}

/// Decision returned by the independent Guardian review agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GuardianVerdict {
    pub approved: bool,
    pub summary: String,
    pub concerns: Vec<String>,
    pub blocked_step_ids: Vec<String>,
    pub suggested_revisions: Vec<String>,
}

/// Single post-action check emitted by the Verifier agent or deterministic probes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationCheck {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

/// Aggregated result of post-execution verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationResult {
    pub passed: bool,
    pub should_rollback: bool,
    pub summary: String,
    pub checks: Vec<VerificationCheck>,
}

/// Built-in reversible performance mode profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceModeKind {
    Gaming,
    DevCleanup,
    BatterySaver,
}

impl fmt::Display for PerformanceModeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PerformanceModeKind::Gaming => write!(f, "gaming"),
            PerformanceModeKind::DevCleanup => write!(f, "dev_cleanup"),
            PerformanceModeKind::BatterySaver => write!(f, "battery_saver"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_role_and_mode_display_snake_case() {
        assert_eq!(AgentRole::Scout.to_string(), "scout");
        assert_eq!(AgentRole::Guardian.to_string(), "guardian");
        assert_eq!(PerformanceModeKind::Gaming.to_string(), "gaming");
        assert_eq!(PerformanceModeKind::DevCleanup.to_string(), "dev_cleanup");
        assert_eq!(
            PerformanceModeKind::BatterySaver.to_string(),
            "battery_saver"
        );
    }

    #[test]
    fn guardian_verdict_and_verification_round_trip() {
        let verdict = GuardianVerdict {
            approved: false,
            summary: "Missing undo description".to_string(),
            concerns: vec!["Step deletes unverified folder".to_string()],
            blocked_step_ids: vec!["step-2".to_string()],
            suggested_revisions: vec!["Target only verified cache path".to_string()],
        };
        let v_json = serde_json::to_string(&verdict).unwrap();
        let v_parsed: GuardianVerdict = serde_json::from_str(&v_json).unwrap();
        assert_eq!(v_parsed, verdict);

        let result = VerificationResult {
            passed: false,
            should_rollback: true,
            summary: "Free disk dropped unexpectedly".to_string(),
            checks: vec![VerificationCheck {
                name: "disk_space".to_string(),
                passed: false,
                detail: "Expected +1 GB, got -100 MB".to_string(),
            }],
        };
        let r_json = serde_json::to_string(&result).unwrap();
        let r_parsed: VerificationResult = serde_json::from_str(&r_json).unwrap();
        assert_eq!(r_parsed, result);
    }
}
