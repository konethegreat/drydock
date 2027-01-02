# drydock-agents

Multi-agent orchestration coordinating Scout, Planner, Guardian, Executor, and Verifier stages.

## Status

Implemented and verified (Milestone M3).

## Modules

- `scout.rs`: `ScoutAgent` and `ScoutSnapshot` assembling bounded `drydock-scanner` summaries and `drydock-probes` diagnostics without raw full-drive dumps.
- `planner.rs`: `PlannerAgent`, `strip_code_fence()`, and validated `parse_action_plan()` JSON parser.
- `guardian.rs`: Independent read-only `GuardianAgent` and `parse_guardian_verdict()` parser returning structured approve/reject feedback.
- `verifier.rs`: Deterministic `VerifierAgent` comparing pre/post `DiagnosticReport` snapshots (memory spike, volume free-space drop, expected active power plan) and flagging `should_rollback`.
- `orchestrator.rs`: Five-stage `DrydockPipeline` and `ExecutionOptions` enforcing bounded Guardian revision loops, non-bypassable `PolicyGate` override, approval fingerprint matching, transactional execution, and automatic rollback on Verifier regression.

## Boundaries

- **Side effects:** Never mutates the OS directly; all execution flows through `drydock-actions`.
- **Verification:** `cargo test -p drydock-agents` (10 unit and end-to-end mock contract tests passing).
