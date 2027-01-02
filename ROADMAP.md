# Roadmap

Drydock ships in vertical milestones. Each milestone produces working, tested code before the next begins, and every mutating capability is paired with automated safety and rollback tests.

## M0: Bootstrap, Architecture, and Safety Spec (Current)

- **Goal:** Establish the public repository, AgentOS fleet rules, architecture boundaries, safety contract, and workspace directory layout.
- **Deliverables:** `README.md`, `ARCHITECTURE.md`, `SAFETY_MODEL.md`, `ROADMAP.md`, `CONTRIBUTING.md`, design spec, and per-crate/per-app READMEs.
- **Verification:** Law 2 compliance scan (zero em/en dashes, zero deferred-work markers, zero banned buzzwords), relative link check, PR #1 review.

## M1: Core Types, Fast Disk Scanner, and Bloat Detector (Done)

- **Goal:** Deliver the first runnable Rust crates that map storage accurately and identify safe, regenerable bloat locally without calling any LLM.
- **Deliverables (Shipped in PR #2-#10):**
  - `Cargo.toml` workspace root and `.github/workflows/ci.yml` Windows CI workflow.
  - `crates/drydock-core`: error types, `RiskTier`, `ActionPlan` (SHA-256 fingerprinting), `ScanSummary`, `DiagnosticReport`, `SessionState` rollback machine, agent verdict types, and `schemars` JSON Schema generators (25 tests).
  - `crates/drydock-scanner`: `ArenaTree`, `StringPool`, `ExtInterner`, 16-rule `BloatRegistry` (including exact `user_temp` suffix matching and sibling `Cargo.toml` guard), parallel `rayon` directory walker, and bounded 50-item drill-down tools (13 tests).
- **Note:** Direct elevated NTFS `$MFT` parsing and macOS/Linux bulk syscall fast paths remain queued for platform-optimization follow-ups (M6).
- **Verification:**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace` (38 passed, 0 failed)

## M2: Diagnostic Probes, Deterministic Policy Gate, and Rollback Journal

- **Goal:** Give Drydock complete read-only visibility into Windows health and a tested, non-bypassable execution and rollback engine.
- **Deliverables:**
  - `crates/drydock-probes`: read-only collectors for CPU/RAM/GPU usage, top processes, startup items, services, active power-plan GUID, and Windows Game Mode state.
  - `crates/drydock-actions`: hardcoded protected path denylist, symlink canonicalization checks, Tier 3 static script linter, OS Recycle Bin and timed `.drydock-quarantine` mover, SQLite rollback journal, and JSONL audit logger.
- **Verification:**
  - `cargo test -p drydock-probes -p drydock-actions`
  - Policy Gate tests proving protected paths, user root wipes, credential stores, traversal/symlink escapes, and unsafe Tier 3 scripts are always rejected.
  - Quarantine and restore round-trip tests preserving file content and original path.
  - Crash-recovery tests simulating an interrupted `applying` journal entry.

## M3: BYOK Provider Layer and Multi-Agent Orchestrator

- **Goal:** Connect user-supplied API keys securely and wire the five-stage Scout -> Planner -> Guardian -> Executor -> Verifier pipeline.
- **Deliverables:**
  - `crates/drydock-byok`: OS keyring integration (`windows`, macOS Keychain, Linux Secret Service) and unified provider adapter for OpenAI, Anthropic, Google Gemini, OpenRouter, and local Ollama, plus optional path redaction.
  - `crates/drydock-agents`: structured JSON tool-calling loop, Scout summary builder, Planner plan generator, independent Guardian critique, bounded retry loop on rejection, and Verifier post-check evaluator.
- **Verification:**
  - `cargo test -p drydock-byok -p drydock-agents`
  - Mock provider contract tests verifying:
    - Scout sends only aggregated summaries, never raw full-drive dumps.
    - Guardian rejects an unsafe or incomplete plan and returns feedback to Planner.
    - Policy Gate blocks an unsafe plan even when both mock Planner and mock Guardian approve it.
    - Verifier triggers automatic rollback when a post-action probe reports regression.
    - API keys never appear in logs, error strings, or serialized journal records.

## M4: Reversible Performance Modes and Process Watchdog

- **Goal:** Ship built-in workload profiles (Gaming Mode, Dev Cleanup, Battery Saver) with automatic revert.
- **Deliverables:**
  - Declarative profile definitions backed by typed `ActionStep` sequences.
  - Process watchdog monitoring target game/app PIDs (for example, Call of Duty) and restoring baseline power plan, priority, and paused background services when the process exits.
  - Startup recovery check restoring unfinished `active` sessions after unexpected shutdowns.
- **Verification:**
  - Integration tests using a dummy target process to confirm apply -> monitor -> exit -> revert -> verify cycle completes and leaves settings identical to the initial snapshot.
  - Simulated crash test confirming the next startup detects the unfinished session and restores cleanly.

## M5: Desktop Application (Tauri v2 + React 19 + TypeScript + Tailwind)

- **Goal:** Deliver the standalone Windows 11 desktop application combining one-click clarity for everyday safety with deep inspection for power users.
- **Deliverables:**
  - `apps/desktop` Tauri v2 backend commands scoped to explicit capabilities (read probes, planning, approval execution, rollback restore, keyring settings).
  - React 19 + TypeScript + Tailwind UI:
    - Storage Overview (interactive treemap/sunburst + bloat categories).
    - Diagnostics view (processes, startup, power plan, thermals, bottlenecks).
    - Performance Modes view (one-click Gaming Mode / Dev Cleanup / Battery Saver with active watchdog status).
    - Multi-Agent Approval Drawer (Scout findings, Planner steps, Guardian verdict, Policy Gate checkmarks, exact canonical paths, and before/after diffs).
    - Rollback History view (session timeline, quarantine browser, one-click restore).
    - BYOK Settings view (provider selection, per-agent model routing, OS keyring status, path redaction toggle).
- **Verification:**
  - `npm run build` and `npm run lint` / type-check (`tsc --noEmit`).
  - `cargo check` inside `apps/desktop/src-tauri` (run sequentially after frontend checks).
  - Manual end-to-end smoke test on Windows 11 covering scan -> plan -> Guardian review -> approve -> quarantine -> restore -> Gaming Mode revert.

## M6: Cross-Platform Parity and Phase 2 Mobile Companion

- **Goal:** Extend the proven desktop core to macOS, Linux, optional MCP server exposure, and mobile targets.
- **Deliverables:**
  - macOS (`getattrlistbulk`, APFS snapshot awareness, Keychain) and Linux (`getdents64`/`statx`, Secret Service, systemd/powerprofilesctl) backends.
  - Optional `drydock-mcp` adapter so external coding agents can call Drydock's read probes and Policy-Gated actions.
  - `apps/mobile`: Android storage cleaner (`MANAGE_EXTERNAL_STORAGE` + optional Shizuku/ADB tuning) and iOS companion (Photos library cleanup + paired remote control for desktop machines).
- **Verification:**
  - Platform CI checks across Windows, macOS, and Linux.
  - Android emulator/device permission and scan tests.
  - iOS PhotoKit cleanup and encrypted LAN pairing tests.
