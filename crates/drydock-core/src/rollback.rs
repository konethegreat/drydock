//! Rollback journal session state machine, inverse operations, and audit events.

use crate::error::{DrydockError, DrydockResult};
use crate::risk::RiskTier;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

/// Lifecycle state of a mutating Drydock session in the rollback journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Planned,
    Approved,
    Applying,
    Active,
    Verified,
    Reverted,
    FailedReverted,
}

impl SessionState {
    /// Returns true if transitioning from `self` to `next` is permitted.
    pub fn can_transition_to(self, next: SessionState) -> bool {
        matches!(
            (self, next),
            (SessionState::Planned, SessionState::Approved)
                | (SessionState::Approved, SessionState::Applying)
                | (SessionState::Applying, SessionState::Active)
                | (SessionState::Applying, SessionState::Verified)
                | (SessionState::Applying, SessionState::FailedReverted)
                | (SessionState::Active, SessionState::Verified)
                | (SessionState::Active, SessionState::Reverted)
                | (SessionState::Active, SessionState::FailedReverted)
                | (SessionState::Verified, SessionState::Reverted)
                | (SessionState::Verified, SessionState::FailedReverted)
        )
    }

    /// Validates and returns the next state, or returns `InvalidStateTransition`.
    pub fn transition(self, next: SessionState) -> DrydockResult<SessionState> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(DrydockError::InvalidStateTransition {
                from: self.to_string(),
                to: next.to_string(),
            })
        }
    }

    /// True when the session was interrupted mid-run and warrants crash recovery on startup.
    pub fn needs_crash_recovery(self) -> bool {
        matches!(self, SessionState::Applying | SessionState::Active)
    }
}

impl fmt::Display for SessionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionState::Planned => write!(f, "planned"),
            SessionState::Approved => write!(f, "approved"),
            SessionState::Applying => write!(f, "applying"),
            SessionState::Active => write!(f, "active"),
            SessionState::Verified => write!(f, "verified"),
            SessionState::Reverted => write!(f, "reverted"),
            SessionState::FailedReverted => write!(f, "failed_reverted"),
        }
    }
}

/// Inverse operation recorded before mutating system state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RollbackOperation {
    /// Restore a quarantined file or folder to its original canonical path.
    RestoreFromQuarantine {
        quarantine_id: String,
        original_path: String,
        sha256: String,
    },
    /// Restore the previously active OS power plan GUID.
    RestorePowerPlan { previous_guid: String },
    /// Restore the previous Game Mode toggle value.
    RestoreGameMode { previous_enabled: bool },
    /// Restore a process priority level for a PID.
    RestoreProcessPriority { pid: u32, previous_priority: String },
    /// Restore a startup entry enabled state.
    RestoreStartupEntry {
        entry_id: String,
        previous_enabled: bool,
    },
    /// Restore an OS service running state.
    RestoreServiceState {
        service_name: String,
        previous_running: bool,
    },
    /// Execute a paired undo script for a Tier 3 action.
    RunUndoScript { shell: String, undo_script: String },
    /// Informational marker for actions restored via OS Recycle Bin.
    ManualRecycleBinRestore { original_path: String },
}

/// Persistent rollback journal record for a single session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RollbackEntry {
    pub session_id: Uuid,
    pub plan_id: Uuid,
    pub plan_fingerprint: String,
    pub goal: String,
    pub risk_tier: RiskTier,
    pub state: SessionState,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub watchdog_pid: Option<u32>,
    pub operations: Vec<RollbackOperation>,
    pub notes: Option<String>,
}

/// Append-only audit line emitted to the JSONL audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AuditEvent {
    pub timestamp: DateTime<Utc>,
    pub session_id: Uuid,
    pub event_type: String,
    pub state: SessionState,
    pub detail: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_lifecycle_transitions_succeed() {
        let s = SessionState::Planned
            .transition(SessionState::Approved)
            .unwrap()
            .transition(SessionState::Applying)
            .unwrap()
            .transition(SessionState::Active)
            .unwrap()
            .transition(SessionState::Reverted)
            .unwrap();
        assert_eq!(s, SessionState::Reverted);
    }

    #[test]
    fn invalid_transitions_are_rejected() {
        assert!(SessionState::Planned
            .transition(SessionState::Verified)
            .is_err());
        assert!(SessionState::Reverted
            .transition(SessionState::Applying)
            .is_err());
        assert!(SessionState::Planned
            .transition(SessionState::Applying)
            .is_err());
    }

    #[test]
    fn crash_recovery_flags_unfinished_states_only() {
        assert!(SessionState::Applying.needs_crash_recovery());
        assert!(SessionState::Active.needs_crash_recovery());
        assert!(!SessionState::Planned.needs_crash_recovery());
        assert!(!SessionState::Verified.needs_crash_recovery());
        assert!(!SessionState::Reverted.needs_crash_recovery());
        assert!(!SessionState::FailedReverted.needs_crash_recovery());
    }

    #[test]
    fn rollback_entry_round_trips_json() {
        let now = DateTime::from_timestamp(1_767_000_000, 0).unwrap();
        let entry = RollbackEntry {
            session_id: Uuid::nil(),
            plan_id: Uuid::nil(),
            plan_fingerprint: "abc123".to_string(),
            goal: "Gaming mode".to_string(),
            risk_tier: RiskTier::Tier1SafeReversible,
            state: SessionState::Active,
            created_at: now,
            updated_at: now,
            watchdog_pid: Some(4242),
            operations: vec![RollbackOperation::RestorePowerPlan {
                previous_guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            }],
            notes: None,
        };
        let json = serde_json::to_string(&entry).unwrap();
        let parsed: RollbackEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, entry);
    }
}
