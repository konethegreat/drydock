# drydock-actions

The sole mutating crate in Drydock. Enforces the deterministic Policy Gate, manages Recycle Bin and timed quarantine, records the SQLite rollback journal, and runs the Performance Mode process watchdog.

## Status

Implemented and verified (Milestone M2).

## Modules

- `policy/paths.rs`: Canonical path resolver and hardcoded protected path denylist blocking OS roots on any drive letter, raw devices, user profile/library root wipes, credential stores, `studio.db`, and Drydock internal state.
- `policy/script_linter.rs`: Static Tier 3 script linter enforcing shell allowlist, non-empty paired undo script, and blocking remote fetch-and-execute, disk/boot commands, security tampering, obfuscated execution, and core registry hive wipes across both scripts.
- `policy/mod.rs`: `PolicyGate` enforcing monotonic `RiskTier` escalation, mandatory rollback descriptions, protected service/PID blocks, power GUID validation, Tier 3 gating, and SHA-256 plan fingerprint binding.
- `quarantine.rs`: `QuarantineManager` storing items under `.drydock-quarantine/<session-id>/` with SHA-256 file and directory manifests, free-space guard, integrity-checked restore, and expired purge.
- `journal.rs`: `RollbackJournal` backed by `rusqlite 0.32` (`bundled`) plus append-only JSONL audit log, validated `SessionState` transitions, crash-recovery query (`find_unfinished_sessions`), and `redact_secrets()`.
- `executor.rs`: `SystemBackend` trait (`WindowsSystemBackend` using `powercfg`, `reg`, and Shell Recycle Bin), and transactional `ActionExecutor` with automatic LIFO rollback on mid-session failure.
- `watchdog.rs`: `is_pid_alive()` and `wait_and_revert()` automatically reverting active Performance Modes when the target process exits.
- `modes.rs`: Declarative plan builders (`build_gaming_mode_plan`, `build_dev_cleanup_plan`, `build_battery_saver_plan`, `build_mode_plan`) verified against `PolicyGate`.

## Boundaries

- **Side effects:** Executes mutations only after passing `PolicyGate`, verifying the approved plan fingerprint, and writing the pre-action journal snapshot.
- **Verification:** `cargo test -p drydock-actions` (26 unit and integration tests passing).
