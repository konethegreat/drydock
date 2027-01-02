//! Transactional action executor gated by `PolicyGate` and backed by `RollbackJournal`.

use crate::journal::RollbackJournal;
use crate::policy::PolicyGate;
use crate::quarantine::QuarantineManager;
use chrono::Utc;
use drydock_core::{
    ActionKind, ActionPlan, DrydockError, DrydockResult, GameModeStatus, RollbackEntry,
    RollbackOperation, SessionState,
};
use drydock_probes::{collect_game_mode_status, collect_power_plans};
use std::path::Path;
use std::process::Command;
use uuid::Uuid;

/// Injectable OS side-effect boundary allowing safe deterministic unit tests.
pub trait SystemBackend {
    /// Returns the currently active power-plan GUID, if available.
    fn active_power_plan_guid(&self) -> Option<String>;
    /// Activates the given power-plan GUID.
    fn set_power_plan_guid(&mut self, guid: &str) -> DrydockResult<()>;
    /// Queries whether Windows Game Mode is enabled.
    fn game_mode_enabled(&self) -> Option<bool>;
    /// Sets Windows Game Mode enabled/disabled.
    fn set_game_mode(&mut self, enabled: bool) -> DrydockResult<()>;
    /// Moves `path` to the OS Recycle Bin.
    fn recycle_path(&mut self, path: &Path) -> DrydockResult<()>;
}

/// Real Windows backend using native `powercfg`, `reg`, and Shell Recycle Bin APIs.
#[derive(Debug, Default)]
pub struct WindowsSystemBackend;

impl SystemBackend for WindowsSystemBackend {
    fn active_power_plan_guid(&self) -> Option<String> {
        collect_power_plans()
            .into_iter()
            .find(|p| p.is_active)
            .map(|p| p.guid)
    }

    fn set_power_plan_guid(&mut self, guid: &str) -> DrydockResult<()> {
        if !cfg!(windows) {
            return Err(DrydockError::Backend(
                "powercfg is only available on Windows".to_string(),
            ));
        }
        let status = Command::new("powercfg")
            .args(["/setactive", guid])
            .status()
            .map_err(|e| DrydockError::Backend(format!("failed to invoke powercfg: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(DrydockError::Backend(format!(
                "powercfg /setactive {guid} exited with {status}"
            )))
        }
    }

    fn game_mode_enabled(&self) -> Option<bool> {
        match collect_game_mode_status() {
            GameModeStatus::Enabled => Some(true),
            GameModeStatus::Disabled => Some(false),
            _ => None,
        }
    }

    fn set_game_mode(&mut self, enabled: bool) -> DrydockResult<()> {
        if !cfg!(windows) {
            return Err(DrydockError::Backend(
                "Game Mode registry toggle is only available on Windows".to_string(),
            ));
        }
        let value = if enabled { "1" } else { "0" };
        let status = Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\GameBar",
                "/v",
                "AutoGameModeEnabled",
                "/t",
                "REG_DWORD",
                "/d",
                value,
                "/f",
            ])
            .status()
            .map_err(|e| DrydockError::Backend(format!("failed to invoke reg add: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(DrydockError::Backend(format!(
                "reg add AutoGameModeEnabled failed with {status}"
            )))
        }
    }

    fn recycle_path(&mut self, path: &Path) -> DrydockResult<()> {
        if !cfg!(windows) {
            return Err(DrydockError::Backend(
                "Windows Recycle Bin backend is only available on Windows".to_string(),
            ));
        }
        let escaped = path.to_string_lossy().replace('\'', "''");
        let cmd = if path.is_dir() {
            format!(
                "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory('{escaped}','OnlyErrorDialogs','SendToRecycleBin')"
            )
        } else {
            format!(
                "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{escaped}','OnlyErrorDialogs','SendToRecycleBin')"
            )
        };
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
            .status()
            .map_err(|e| {
                DrydockError::Backend(format!("failed to send path to Recycle Bin: {e}"))
            })?;
        if status.success() {
            Ok(())
        } else {
            Err(DrydockError::Backend(format!(
                "Recycle Bin move failed with {status}"
            )))
        }
    }
}

/// Summary returned after executing an approved plan.
#[derive(Debug, Clone)]
pub struct ExecutionReport {
    pub session_id: Uuid,
    pub state: SessionState,
    pub executed_steps: usize,
    pub rollback_ops_recorded: usize,
}

/// Executes approved plans strictly after Policy Gate validation and journal logging.
pub struct ActionExecutor<'a, B: SystemBackend> {
    policy: &'a PolicyGate,
    quarantine: &'a QuarantineManager,
    journal: &'a RollbackJournal,
    backend: &'a mut B,
}

impl<'a, B: SystemBackend> ActionExecutor<'a, B> {
    /// Creates a new transactional executor wired to policy, quarantine, journal, and OS backend.
    pub fn new(
        policy: &'a PolicyGate,
        quarantine: &'a QuarantineManager,
        journal: &'a RollbackJournal,
        backend: &'a mut B,
    ) -> Self {
        Self {
            policy,
            quarantine,
            journal,
            backend,
        }
    }

    /// Borrows the configured OS backend (useful for post-execution verification).
    pub fn backend(&self) -> &B {
        self.backend
    }

    /// Evaluates policy, confirms approval fingerprint, records rollback entries, and executes.
    ///
    /// Automatically rolls back recorded operations if any step fails mid-session.
    pub fn execute_plan(
        &mut self,
        plan: &ActionPlan,
        approved_fingerprint: &str,
        keep_active_for_watchdog: bool,
        watchdog_pid: Option<u32>,
    ) -> DrydockResult<ExecutionReport> {
        let decision = self.policy.evaluate_plan(plan);
        if !decision.allowed {
            let reason = decision
                .violations
                .iter()
                .map(|v| format!("{}: {}", v.code, v.message))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(DrydockError::PolicyDenied(reason));
        }

        if decision.plan_fingerprint != approved_fingerprint {
            return Err(DrydockError::PolicyDenied(
                "approval fingerprint does not match the evaluated plan".to_string(),
            ));
        }

        let session_id = Uuid::new_v4();
        let now = Utc::now();
        let entry = RollbackEntry {
            session_id,
            plan_id: plan.plan_id,
            plan_fingerprint: decision.plan_fingerprint.clone(),
            goal: plan.goal.clone(),
            risk_tier: decision.effective_tier,
            state: SessionState::Planned,
            created_at: now,
            updated_at: now,
            watchdog_pid,
            operations: Vec::new(),
            notes: None,
        };
        self.journal.record_session(&entry)?;
        self.journal.transition_state(
            session_id,
            SessionState::Approved,
            Some("fingerprint matched"),
        )?;
        self.journal
            .transition_state(session_id, SessionState::Applying, None)?;

        let mut executed = 0usize;
        for step in &plan.steps {
            if let Err(err) = self.apply_step(session_id, &step.action) {
                let _ = self.rollback_session(
                    session_id,
                    SessionState::FailedReverted,
                    &format!("step '{}' failed: {err}", step.id),
                );
                return Err(err);
            }
            executed += 1;
        }

        let target_state = if keep_active_for_watchdog {
            SessionState::Active
        } else {
            SessionState::Verified
        };
        self.journal
            .transition_state(session_id, target_state, Some("all steps applied"))?;

        let stored = self.journal.get_session(session_id)?;
        Ok(ExecutionReport {
            session_id,
            state: stored.state,
            executed_steps: executed,
            rollback_ops_recorded: stored.operations.len(),
        })
    }

    fn apply_step(&mut self, session_id: Uuid, kind: &ActionKind) -> DrydockResult<()> {
        match kind {
            ActionKind::QuarantinePath { path } => {
                let manifest = self
                    .quarantine
                    .quarantine(session_id, Path::new(path), None)?;
                self.journal.append_operation(
                    session_id,
                    RollbackOperation::RestoreFromQuarantine {
                        quarantine_id: manifest.quarantine_id,
                        original_path: manifest.original_path,
                        sha256: manifest.sha256,
                    },
                )?;
                Ok(())
            }
            ActionKind::RecyclePath { path } => {
                self.journal.append_operation(
                    session_id,
                    RollbackOperation::ManualRecycleBinRestore {
                        original_path: path.clone(),
                    },
                )?;
                self.backend.recycle_path(Path::new(path))
            }
            ActionKind::SwitchPowerPlan { target_guid, .. } => {
                if let Some(prev) = self.backend.active_power_plan_guid() {
                    self.journal.append_operation(
                        session_id,
                        RollbackOperation::RestorePowerPlan {
                            previous_guid: prev,
                        },
                    )?;
                }
                self.backend.set_power_plan_guid(target_guid)
            }
            ActionKind::SetGameMode { enabled } => {
                if let Some(prev) = self.backend.game_mode_enabled() {
                    self.journal.append_operation(
                        session_id,
                        RollbackOperation::RestoreGameMode {
                            previous_enabled: prev,
                        },
                    )?;
                }
                self.backend.set_game_mode(*enabled)
            }
            ActionKind::CreateRestorePoint { .. } => Ok(()),
            ActionKind::SetProcessPriority { .. }
            | ActionKind::SetStartupEntry { .. }
            | ActionKind::SetServiceState { .. }
            | ActionKind::RunCustomScript { .. } => Err(DrydockError::Backend(
                "action kind requires platform adapter execution in a later milestone".to_string(),
            )),
        }
    }

    /// Reverts all recorded operations for `session_id` in reverse (LIFO) order.
    pub fn rollback_session(
        &mut self,
        session_id: Uuid,
        final_state: SessionState,
        note: &str,
    ) -> DrydockResult<usize> {
        let entry = self.journal.get_session(session_id)?;
        let mut reverted = 0usize;
        for op in entry.operations.iter().rev() {
            match op {
                RollbackOperation::RestoreFromQuarantine { quarantine_id, .. } => {
                    self.quarantine.restore(session_id, quarantine_id)?;
                    reverted += 1;
                }
                RollbackOperation::RestorePowerPlan { previous_guid } => {
                    self.backend.set_power_plan_guid(previous_guid)?;
                    reverted += 1;
                }
                RollbackOperation::RestoreGameMode { previous_enabled } => {
                    self.backend.set_game_mode(*previous_enabled)?;
                    reverted += 1;
                }
                RollbackOperation::ManualRecycleBinRestore { .. }
                | RollbackOperation::RestoreProcessPriority { .. }
                | RollbackOperation::RestoreStartupEntry { .. }
                | RollbackOperation::RestoreServiceState { .. }
                | RollbackOperation::RunUndoScript { .. } => {}
            }
        }
        self.journal
            .transition_state(session_id, final_state, Some(note))?;
        Ok(reverted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drydock_core::{ActionStep, RiskTier};
    use std::fs;
    use tempfile::tempdir;

    struct MockBackend {
        active_guid: String,
        game_mode: bool,
        fail_next_game_mode: bool,
    }

    impl SystemBackend for MockBackend {
        fn active_power_plan_guid(&self) -> Option<String> {
            Some(self.active_guid.clone())
        }
        fn set_power_plan_guid(&mut self, guid: &str) -> DrydockResult<()> {
            self.active_guid = guid.to_string();
            Ok(())
        }
        fn game_mode_enabled(&self) -> Option<bool> {
            Some(self.game_mode)
        }
        fn set_game_mode(&mut self, enabled: bool) -> DrydockResult<()> {
            if self.fail_next_game_mode {
                self.fail_next_game_mode = false;
                return Err(DrydockError::Backend("simulated failure".to_string()));
            }
            self.game_mode = enabled;
            Ok(())
        }
        fn recycle_path(&mut self, _path: &Path) -> DrydockResult<()> {
            Ok(())
        }
    }

    #[test]
    fn refuses_execution_when_policy_denies_or_fingerprint_mismatches() {
        let dir = tempdir().unwrap();
        let policy = PolicyGate::default();
        let quarantine = QuarantineManager::new(dir.path().join("q"), 7);
        let journal = RollbackJournal::open_in_memory(dir.path().join("audit.jsonl")).unwrap();
        let mut backend = MockBackend {
            active_guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            game_mode: false,
            fail_next_game_mode: false,
        };

        let unsafe_plan = ActionPlan {
            plan_id: Uuid::new_v4(),
            goal: "Bad delete".to_string(),
            summary: "Try deleting System32".to_string(),
            created_at: Utc::now(),
            steps: vec![ActionStep {
                id: "s1".to_string(),
                title: "Delete system".to_string(),
                rationale: "Bad".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::QuarantinePath {
                    path: r"C:\Windows\System32".to_string(),
                },
                estimated_bytes_reclaimed: 100,
                rollback_description: "Restore".to_string(),
            }],
            watchdog_executable: None,
        };
        let fp = unsafe_plan.fingerprint().unwrap();
        let mut exec = ActionExecutor::new(&policy, &quarantine, &journal, &mut backend);
        assert!(matches!(
            exec.execute_plan(&unsafe_plan, &fp, false, None),
            Err(DrydockError::PolicyDenied(_))
        ));

        let safe_plan = ActionPlan {
            steps: vec![ActionStep {
                id: "gm".to_string(),
                title: "Enable Game Mode".to_string(),
                rationale: "Gaming".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::SetGameMode { enabled: true },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore Game Mode".to_string(),
            }],
            ..unsafe_plan
        };
        assert!(matches!(
            exec.execute_plan(&safe_plan, "wrong-fingerprint", false, None),
            Err(DrydockError::PolicyDenied(_))
        ));
    }

    #[test]
    fn rolls_back_earlier_steps_automatically_when_later_step_fails() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("shader.bin");
        fs::write(&file, b"shaders").unwrap();

        let policy = PolicyGate::default();
        let quarantine = QuarantineManager::new(dir.path().join("q"), 7);
        let journal = RollbackJournal::open_in_memory(dir.path().join("audit.jsonl")).unwrap();
        let mut backend = MockBackend {
            active_guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            game_mode: false,
            fail_next_game_mode: true,
        };

        let plan = ActionPlan {
            plan_id: Uuid::new_v4(),
            goal: "Gaming boost".to_string(),
            summary: "Quarantine, switch power, toggle game mode".to_string(),
            created_at: Utc::now(),
            steps: vec![
                ActionStep {
                    id: "s1".to_string(),
                    title: "Quarantine shader".to_string(),
                    rationale: "Cache".to_string(),
                    requested_tier: RiskTier::Tier1SafeReversible,
                    action: ActionKind::QuarantinePath {
                        path: file.to_string_lossy().into_owned(),
                    },
                    estimated_bytes_reclaimed: 7,
                    rollback_description: "Restore from quarantine".to_string(),
                },
                ActionStep {
                    id: "s2".to_string(),
                    title: "High perf power".to_string(),
                    rationale: "Gaming".to_string(),
                    requested_tier: RiskTier::Tier1SafeReversible,
                    action: ActionKind::SwitchPowerPlan {
                        target_guid: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".to_string(),
                        target_name: "High performance".to_string(),
                    },
                    estimated_bytes_reclaimed: 0,
                    rollback_description: "Restore Balanced".to_string(),
                },
                ActionStep {
                    id: "s3".to_string(),
                    title: "Enable Game Mode".to_string(),
                    rationale: "Gaming".to_string(),
                    requested_tier: RiskTier::Tier1SafeReversible,
                    action: ActionKind::SetGameMode { enabled: true },
                    estimated_bytes_reclaimed: 0,
                    rollback_description: "Restore Game Mode".to_string(),
                },
            ],
            watchdog_executable: None,
        };
        let fp = plan.fingerprint().unwrap();
        let mut exec = ActionExecutor::new(&policy, &quarantine, &journal, &mut backend);
        assert!(exec.execute_plan(&plan, &fp, true, None).is_err());

        // Original file and power plan must be restored after automatic LIFO rollback.
        assert!(file.exists());
        assert_eq!(fs::read(&file).unwrap(), b"shaders");
        assert_eq!(backend.active_guid, "381b4222-f694-41f0-9685-ff5bb260df2e");
        let sessions = journal.list_sessions().unwrap();
        assert_eq!(sessions[0].state, SessionState::FailedReverted);
    }
}
