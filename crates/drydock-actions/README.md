# drydock-actions

The sole mutating crate in Drydock. Enforces the deterministic Policy Gate, manages Recycle Bin and timed quarantine, records the rollback journal, and runs the Performance Mode process watchdog.

## Responsibilities

- **Deterministic Policy Gate:** Hardcoded Rust invariant checker verifying every `ActionStep` against the protected path denylist, user-root wipe prevention, credential store protection, canonicalized symlink/junction checks, and Tier 3 static script linting rules.
- **Quarantine and Recycle Bin:** Moves Tier 1 removed files to the OS Recycle Bin or timed `.drydock-quarantine/<session-id>/` storage with restoration manifests. Never performs direct permanent unlink by default.
- **Rollback Journal and Audit Log:** Persists pre-action snapshots and session state transitions (`planned` -> `approved` -> `applying` -> `active` -> `verified` -> `reverted`) in SQLite plus an append-only JSONL audit log.
- **Process Watchdog and Crash Recovery:** Tracks active Performance Mode target PIDs (for example, game executables) to revert power plans, priorities, and paused services automatically on exit, and detects unfinished sessions on next startup.

## Boundaries

- **Side effects:** Executes mutations **only** after passing the Policy Gate, writing the pre-action journal snapshot, and receiving explicit approval flags matching the step's `RiskTier`.
- **Dependencies:** `drydock-core`, `drydock-probes` (for pre/post snapshots), SQLite, and platform OS APIs.

## Test Strategy (M2 and M4)

- Exhaustive Policy Gate unit tests covering protected OS paths, credential stores, traversal/symlink escapes, and blocked vs. allowed Tier 3 scripts.
- Quarantine move and one-click restore round-trip tests verifying byte-identical recovery.
- Watchdog integration tests using a dummy target process and simulated crash recovery tests.
