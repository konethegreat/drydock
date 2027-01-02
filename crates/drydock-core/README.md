# drydock-core

Shared domain types, schemas, risk tiers, and error definitions used across every Drydock crate.

## Status

Implemented and verified (Milestone M1).

## Modules

- `error.rs`: `DrydockError` and `DrydockResult`.
- `risk.rs`: `RiskTier` with monotonic `upgrade_to` escalation and approval requirements.
- `action.rs`: `ActionKind`, `ActionStep`, `ActionPlan` (with deterministic SHA-256 `fingerprint()`), `PolicyViolation`, and `PolicyDecision`.
- `scan.rs`: `BloatCategory`, `BloatMatch`, `DirectorySummary`, `ScanErrorCount`, `VolumeStats`, and `ScanSummary`.
- `diagnostics.rs`: `ProcessInfo`, `StartupEntry`, `PowerPlanInfo`, `GameModeStatus`, `SystemTelemetry`, `BottleneckSeverity`, `Bottleneck`, and `DiagnosticReport`.
- `rollback.rs`: `SessionState` transition machine (with crash-recovery detection), `RollbackOperation`, `RollbackEntry`, and `AuditEvent`.
- `agent.rs`: `AgentRole`, `GuardianVerdict`, `VerificationCheck`, `VerificationResult`, and `PerformanceModeKind`.
- `schema.rs`: canonical `schemars` JSON Schema generators for agent and IPC contracts.

## Boundaries

- **Side effects:** None. Pure data types, validation helpers, and schema generation.
- **Verification:** `cargo test -p drydock-core` (25 unit tests passing).
