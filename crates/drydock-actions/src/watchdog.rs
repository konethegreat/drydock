//! Process watchdog that reverts temporary Performance Modes when a target PID exits.

use crate::executor::{ActionExecutor, SystemBackend};
use drydock_core::{DrydockResult, SessionState};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Checks whether a numeric process ID is currently alive on the host OS.
pub fn is_pid_alive(pid: u32) -> bool {
    drydock_probes::collect_top_processes(100)
        .iter()
        .any(|p| p.pid == pid)
}

/// Outcome returned when `wait_and_revert` finishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchdogOutcome {
    /// Target process exited and the session was reverted cleanly.
    RevertedOnExit { reverted_ops: usize },
    /// Timed out before the target process exited; session remains `Active`.
    TimedOut,
}

/// Polls `is_running(pid)` until the process exits or `timeout` elapses, then reverts the session.
pub fn wait_and_revert<B, F>(
    executor: &mut ActionExecutor<'_, B>,
    session_id: Uuid,
    pid: u32,
    poll_interval: Duration,
    timeout: Duration,
    mut is_running: F,
) -> DrydockResult<WatchdogOutcome>
where
    B: SystemBackend,
    F: FnMut(u32) -> bool,
{
    let started = Instant::now();
    while is_running(pid) {
        if started.elapsed() >= timeout {
            return Ok(WatchdogOutcome::TimedOut);
        }
        std::thread::sleep(poll_interval);
    }
    let reverted_ops = executor.rollback_session(
        session_id,
        SessionState::Reverted,
        &format!("watchdog detected exit of PID {pid}"),
    )?;
    Ok(WatchdogOutcome::RevertedOnExit { reverted_ops })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::RollbackJournal;
    use crate::policy::PolicyGate;
    use crate::quarantine::QuarantineManager;
    use chrono::Utc;
    use drydock_core::{ActionKind, ActionPlan, ActionStep, RiskTier};
    use std::path::Path;
    use tempfile::tempdir;

    struct DummyBackend {
        guid: String,
    }

    impl SystemBackend for DummyBackend {
        fn active_power_plan_guid(&self) -> Option<String> {
            Some(self.guid.clone())
        }
        fn set_power_plan_guid(&mut self, guid: &str) -> DrydockResult<()> {
            self.guid = guid.to_string();
            Ok(())
        }
        fn game_mode_enabled(&self) -> Option<bool> {
            Some(false)
        }
        fn set_game_mode(&mut self, _enabled: bool) -> DrydockResult<()> {
            Ok(())
        }
        fn recycle_path(&mut self, _path: &Path) -> DrydockResult<()> {
            Ok(())
        }
    }

    #[test]
    fn reverts_active_gaming_session_when_target_pid_exits() {
        let dir = tempdir().unwrap();
        let policy = PolicyGate::default();
        let quarantine = QuarantineManager::new(dir.path().join("q"), 7);
        let journal = RollbackJournal::open_in_memory(dir.path().join("audit.jsonl")).unwrap();
        let mut backend = DummyBackend {
            guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
        };

        let plan = ActionPlan {
            plan_id: Uuid::new_v4(),
            goal: "Gaming mode".to_string(),
            summary: "Switch to high performance".to_string(),
            created_at: Utc::now(),
            steps: vec![ActionStep {
                id: "p1".to_string(),
                title: "High perf".to_string(),
                rationale: "Gaming".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::SwitchPowerPlan {
                    target_guid: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".to_string(),
                    target_name: "High performance".to_string(),
                },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore Balanced".to_string(),
            }],
            watchdog_executable: Some("cod.exe".to_string()),
        };
        let fp = plan.fingerprint().unwrap();
        let mut exec = ActionExecutor::new(&policy, &quarantine, &journal, &mut backend);
        let report = exec.execute_plan(&plan, &fp, true, Some(9999)).unwrap();
        assert_eq!(report.state, SessionState::Active);
        assert_eq!(exec.backend().guid, "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");

        let mut checks = 0u8;
        let outcome = wait_and_revert(
            &mut exec,
            report.session_id,
            9999,
            Duration::from_millis(1),
            Duration::from_secs(1),
            |_| {
                checks += 1;
                checks < 3
            },
        )
        .unwrap();

        assert_eq!(outcome, WatchdogOutcome::RevertedOnExit { reverted_ops: 1 });
        assert_eq!(backend.guid, "381b4222-f694-41f0-9685-ff5bb260df2e");
        assert_eq!(
            journal.get_session(report.session_id).unwrap().state,
            SessionState::Reverted
        );
    }

    #[test]
    fn returns_timed_out_without_reverting_if_process_stays_alive() {
        let dir = tempdir().unwrap();
        let policy = PolicyGate::default();
        let quarantine = QuarantineManager::new(dir.path().join("q"), 7);
        let journal = RollbackJournal::open_in_memory(dir.path().join("audit.jsonl")).unwrap();
        let mut backend = DummyBackend {
            guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
        };
        let plan = ActionPlan {
            plan_id: Uuid::new_v4(),
            goal: "Gaming".to_string(),
            summary: "Switch".to_string(),
            created_at: Utc::now(),
            steps: vec![ActionStep {
                id: "p1".to_string(),
                title: "High perf".to_string(),
                rationale: "Gaming".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::SwitchPowerPlan {
                    target_guid: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".to_string(),
                    target_name: "High performance".to_string(),
                },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore".to_string(),
            }],
            watchdog_executable: None,
        };
        let fp = plan.fingerprint().unwrap();
        let mut exec = ActionExecutor::new(&policy, &quarantine, &journal, &mut backend);
        let report = exec.execute_plan(&plan, &fp, true, Some(1234)).unwrap();

        let outcome = wait_and_revert(
            &mut exec,
            report.session_id,
            1234,
            Duration::from_millis(5),
            Duration::from_millis(10),
            |_| true,
        )
        .unwrap();
        assert_eq!(outcome, WatchdogOutcome::TimedOut);
        assert_eq!(exec.backend().guid, "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");
    }
}
