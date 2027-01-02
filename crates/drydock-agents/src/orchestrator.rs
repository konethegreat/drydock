//! Five-stage Drydock multi-agent orchestrator.
//!
//! Flow: Scout -> Planner -> Guardian (bounded retries) -> PolicyGate -> User Approval ->
//! ActionExecutor -> Verifier (automatic rollback on regression).

use crate::guardian::GuardianAgent;
use crate::planner::PlannerAgent;
use crate::scout::ScoutSnapshot;
use crate::verifier::VerifierAgent;
use drydock_actions::{ActionExecutor, ExecutionReport, PolicyGate, SystemBackend};
use drydock_byok::{ByokClient, LlmProvider, SecretVault};
use drydock_core::{
    ActionKind, ActionPlan, DiagnosticReport, DrydockError, DrydockResult, GuardianVerdict,
    PolicyDecision, SessionState, VerificationResult,
};

/// Result of preparing a plan through Scout, Planner, Guardian, and Policy Gate.
#[derive(Debug, Clone)]
pub struct PreparedPlan {
    pub plan: ActionPlan,
    pub guardian_verdict: GuardianVerdict,
    pub policy_decision: PolicyDecision,
    pub revisions_used: usize,
}

impl PreparedPlan {
    /// True only when BOTH the independent Guardian AND deterministic Policy Gate approve.
    pub fn ready_for_user_approval(&self) -> bool {
        self.guardian_verdict.approved && self.policy_decision.allowed
    }
}

/// Approval and watchdog options passed when executing a prepared plan.
#[derive(Debug, Clone)]
pub struct ExecutionOptions {
    pub approved_fingerprint: String,
    pub keep_active_for_watchdog: bool,
    pub watchdog_pid: Option<u32>,
}

/// Outcome of executing an approved plan and running post-action verification.
#[derive(Debug, Clone)]
pub struct PipelineExecutionOutcome {
    pub execution: ExecutionReport,
    pub verification: VerificationResult,
    pub auto_rolled_back: bool,
}

/// Orchestrates planning, independent review, deterministic policy enforcement, and verification.
#[derive(Debug, Clone)]
pub struct DrydockPipeline {
    max_revisions: usize,
}

impl Default for DrydockPipeline {
    fn default() -> Self {
        Self::new(2)
    }
}

impl DrydockPipeline {
    /// Creates a pipeline permitting up to `max_revisions` Planner/Guardian revision rounds.
    pub fn new(max_revisions: usize) -> Self {
        Self {
            max_revisions: max_revisions.min(5),
        }
    }

    /// Runs Planner -> Guardian (with bounded retries) -> non-bypassable `PolicyGate`.
    pub fn prepare_plan<V: SecretVault, P: LlmProvider>(
        &self,
        client: &ByokClient<'_, V, P>,
        policy: &PolicyGate,
        goal: &str,
        snapshot: &ScoutSnapshot,
    ) -> DrydockResult<PreparedPlan> {
        let planner = PlannerAgent;
        let guardian = GuardianAgent;
        let mut feedback: Vec<String> = Vec::new();

        for attempt in 0..=self.max_revisions {
            let plan = planner.plan(client, goal, snapshot, &feedback)?;
            let verdict = guardian.review(client, goal, &plan)?;
            let policy_decision = policy.evaluate_plan(&plan);

            // Never allow a rejected PolicyGate result to silently pass even if Guardian approves.
            if verdict.approved && policy_decision.allowed {
                return Ok(PreparedPlan {
                    plan,
                    guardian_verdict: verdict,
                    policy_decision,
                    revisions_used: attempt,
                });
            }

            if attempt == self.max_revisions {
                return Ok(PreparedPlan {
                    plan,
                    guardian_verdict: verdict,
                    policy_decision,
                    revisions_used: attempt,
                });
            }

            feedback.clear();
            feedback.extend(verdict.concerns.clone());
            feedback.extend(verdict.suggested_revisions.clone());
            for violation in &policy_decision.violations {
                feedback.push(format!(
                    "PolicyGate blocked {}: {}",
                    violation.code, violation.message
                ));
            }
        }

        Err(DrydockError::Backend(
            "pipeline revision loop exited unexpectedly".to_string(),
        ))
    }

    /// Executes a user-approved `PreparedPlan`, verifies post-action state, and rolls back on regression.
    pub fn execute_approved<B, F>(
        &self,
        prepared: &PreparedPlan,
        options: &ExecutionOptions,
        before_report: &DiagnosticReport,
        executor: &mut ActionExecutor<'_, B>,
        collect_after: F,
    ) -> DrydockResult<PipelineExecutionOutcome>
    where
        B: SystemBackend,
        F: FnOnce() -> DiagnosticReport,
    {
        if !prepared.ready_for_user_approval() {
            return Err(DrydockError::PolicyDenied(
                "cannot execute plan unless both Guardian and PolicyGate approve".to_string(),
            ));
        }

        let execution = executor.execute_plan(
            &prepared.plan,
            &options.approved_fingerprint,
            options.keep_active_for_watchdog,
            options.watchdog_pid,
        )?;
        let expected_guid = prepared
            .plan
            .steps
            .iter()
            .rev()
            .find_map(|s| match &s.action {
                ActionKind::SwitchPowerPlan { target_guid, .. } => Some(target_guid.as_str()),
                _ => None,
            });

        let after_report = collect_after();
        let verification = VerifierAgent.verify(before_report, &after_report, expected_guid);
        let mut auto_rolled_back = false;

        if verification.should_rollback {
            executor.rollback_session(
                execution.session_id,
                SessionState::FailedReverted,
                &format!("verifier triggered rollback: {}", verification.summary),
            )?;
            auto_rolled_back = true;
        }

        Ok(PipelineExecutionOutcome {
            execution,
            verification,
            auto_rolled_back,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scout::ScoutAgent;
    use chrono::Utc;
    use drydock_actions::{QuarantineManager, RollbackJournal, SystemBackend};
    use drydock_byok::{
        AgentModelRoute, ApiKey, ByokConfig, CompletionRequest, CompletionResponse, InMemoryVault,
        PathRedactor, ProviderKind,
    };
    use drydock_core::{
        ActionStep, AgentRole, GameModeStatus, PowerPlanInfo, RiskTier, SystemTelemetry,
        VolumeStats,
    };
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::Mutex;
    use tempfile::tempdir;
    use uuid::Uuid;

    struct ScriptedProvider {
        replies: Mutex<VecDeque<String>>,
    }

    impl LlmProvider for ScriptedProvider {
        fn complete(
            &self,
            request: &CompletionRequest,
            _api_key: Option<&ApiKey>,
        ) -> DrydockResult<CompletionResponse> {
            let content = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("missing scripted LLM reply");
            Ok(CompletionResponse {
                content,
                model: request.model.clone(),
                prompt_tokens: Some(10),
                completion_tokens: Some(10),
            })
        }
    }

    struct MockBackend {
        guid: String,
    }

    impl SystemBackend for MockBackend {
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

    fn diag(used_mem: u64, free_disk: u64, active_guid: &str) -> DiagnosticReport {
        DiagnosticReport {
            collected_at: Utc::now(),
            telemetry: SystemTelemetry {
                os_name: "Windows".to_string(),
                os_version: "11".to_string(),
                cpu_brand: "Test".to_string(),
                logical_cores: 8,
                cpu_usage_percent: 10.0,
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
                name: "Scheme".to_string(),
                is_active: true,
            }],
            game_mode: GameModeStatus::Enabled,
            bottlenecks: vec![],
        }
    }

    fn make_client<'a>(
        cfg: ByokConfig,
        vault: &'a InMemoryVault,
        provider: &'a ScriptedProvider,
    ) -> ByokClient<'a, InMemoryVault, ScriptedProvider> {
        ByokClient::new(cfg, vault, provider, PathRedactor::default())
    }

    fn test_config() -> ByokConfig {
        let mut cfg = ByokConfig::with_default(AgentModelRoute {
            provider: ProviderKind::Ollama,
            model: "local-planner".to_string(),
            base_url_override: None,
            temperature: Some(0.0),
            max_tokens: Some(1024),
        });
        cfg.set_role_route(
            AgentRole::Guardian,
            AgentModelRoute {
                provider: ProviderKind::Ollama,
                model: "local-guardian".to_string(),
                base_url_override: None,
                temperature: Some(0.0),
                max_tokens: Some(512),
            },
        );
        cfg
    }

    fn plan_json(path: &str) -> String {
        serde_json::to_string(&ActionPlan {
            plan_id: Uuid::new_v4(),
            goal: "Clean safely".to_string(),
            summary: "Quarantine one path".to_string(),
            created_at: Utc::now(),
            steps: vec![ActionStep {
                id: "s1".to_string(),
                title: "Quarantine".to_string(),
                rationale: "Cache".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::QuarantinePath {
                    path: path.to_string(),
                },
                estimated_bytes_reclaimed: 100,
                rollback_description: "Restore from quarantine".to_string(),
            }],
            watchdog_executable: None,
        })
        .unwrap()
    }

    #[test]
    fn guardian_rejection_triggers_planner_revision_loop() {
        let dir = tempdir().unwrap();
        let cache = dir.path().join("node_modules");
        std::fs::create_dir_all(&cache).unwrap();

        let provider = ScriptedProvider {
            replies: Mutex::new(VecDeque::from([
                plan_json(&cache.to_string_lossy()),
                r#"{"approved":false,"summary":"Clarify target","concerns":["Need explicit cache target"],"blocked_step_ids":["s1"],"suggested_revisions":["Confirm node_modules"]}"#.to_string(),
                plan_json(&cache.to_string_lossy()),
                r#"{"approved":true,"summary":"Approved","concerns":[],"blocked_step_ids":[],"suggested_revisions":[]}"#.to_string(),
            ])),
        };
        let vault = InMemoryVault::default();
        let client = make_client(test_config(), &vault, &provider);
        let snap = ScoutAgent::from_parts(None, diag(500, 100_000_000, "bal"));

        let prepared = DrydockPipeline::default()
            .prepare_plan(&client, &PolicyGate::default(), "Clean cache", &snap)
            .unwrap();
        assert!(prepared.ready_for_user_approval());
        assert_eq!(prepared.revisions_used, 1);
    }

    #[test]
    fn policy_gate_blocks_unsafe_plan_even_when_both_agents_approve() {
        let unsafe_json = plan_json(r"C:\Windows\System32");
        let approve = r#"{"approved":true,"summary":"Looks fine","concerns":[],"blocked_step_ids":[],"suggested_revisions":[]}"#;

        let provider = ScriptedProvider {
            replies: Mutex::new(VecDeque::from([unsafe_json, approve.to_string()])),
        };
        let vault = InMemoryVault::default();
        let client = make_client(test_config(), &vault, &provider);
        let snap = ScoutAgent::from_parts(None, diag(500, 100_000_000, "bal"));

        let prepared = DrydockPipeline::new(0)
            .prepare_plan(&client, &PolicyGate::default(), "Free space", &snap)
            .unwrap();
        assert!(prepared.guardian_verdict.approved);
        assert!(!prepared.policy_decision.allowed);
        assert!(!prepared.ready_for_user_approval());
    }

    #[test]
    fn verifier_regression_triggers_automatic_rollback() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("temp.bin");
        std::fs::write(&file, b"payload").unwrap();

        let policy = PolicyGate::default();
        let quarantine = QuarantineManager::new(dir.path().join("q"), 7);
        let journal = RollbackJournal::open_in_memory(dir.path().join("audit.jsonl")).unwrap();
        let mut backend = MockBackend {
            guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
        };

        let plan: ActionPlan = serde_json::from_str(&plan_json(&file.to_string_lossy())).unwrap();
        let decision = policy.evaluate_plan(&plan);
        let fp = decision.plan_fingerprint.clone();
        let prepared = PreparedPlan {
            plan,
            guardian_verdict: GuardianVerdict {
                approved: true,
                summary: "ok".to_string(),
                concerns: vec![],
                blocked_step_ids: vec![],
                suggested_revisions: vec![],
            },
            policy_decision: decision,
            revisions_used: 0,
        };

        let before = diag(500, 200_000_000, "bal");
        let after_regressed = diag(960, 100_000_000, "bal");
        let mut exec = ActionExecutor::new(&policy, &quarantine, &journal, &mut backend);

        let options = ExecutionOptions {
            approved_fingerprint: fp,
            keep_active_for_watchdog: false,
            watchdog_pid: None,
        };
        let outcome = DrydockPipeline::default()
            .execute_approved(&prepared, &options, &before, &mut exec, || after_regressed)
            .unwrap();

        assert!(outcome.auto_rolled_back);
        assert!(!outcome.verification.passed);
        assert!(file.exists());
        assert_eq!(
            journal
                .get_session(outcome.execution.session_id)
                .unwrap()
                .state,
            SessionState::FailedReverted
        );
    }
}
