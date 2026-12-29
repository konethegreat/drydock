# drydock-core

Shared domain types, schemas, risk tiers, and error definitions used across every Drydock crate.

## Responsibilities

- Define core data models: `ScanSummary`, `DirectoryNode`, `BloatMatch`, `DiagnosticReport`, `ActionPlan`, `ActionStep`, `RiskTier`, `PolicyDecision`, `RollbackEntry`, and `VerificationResult`.
- Provide canonical serde JSON schemas so agent tool calls, Guardian reviews, SQLite journal records, and Tauri IPC commands share one contract.
- Define shared error enums without pulling in OS mutation APIs or HTTP clients.

## Boundaries

- **Side effects:** None. Pure data types, validation helpers, and formatting utilities.
- **Dependencies:** Minimal (`serde`, `serde_json`, `schemars`, `thiserror`, `chrono`/`time` as selected in M1).

## Test Strategy (M1)

- Round-trip serialization tests for all plan, policy, and rollback structs.
- JSON Schema generation snapshots validating agent tool payload shapes.
