# Architecture

Drydock is a local-first desktop application (Windows 11 primary, cross-platform Rust core ready for macOS and Linux) that pairs native system inspection with a bring-your-own-key (BYOK) multi-agent pipeline and a deterministic safety layer.

## System Overview

```mermaid
flowchart TD
    UI["Desktop UI (Tauri v2 + React 19 + TypeScript)"]
    BYOK["BYOK Layer (OS Keyring + Provider Adapters)"]
    Agents["Multi-Agent Orchestrator (drydock-agents)"]
    Scout["Scout Agent (Read-Only Probes)"]
    Planner["Planner Agent (Typed ActionPlan)"]
    Guardian["Guardian Agent (Independent AI Review)"]
    PolicyGate["Deterministic Policy Gate (Rust Invariants)"]
    Executor["Transactional Executor + Process Watchdog"]
    Journal["Rollback Journal (SQLite + JSONL) and Quarantine"]
    Verifier["Verifier Agent (Post-Action Health Check)"]
    Scanner["Fast Disk Scanner (drydock-scanner)"]
    Probes["OS and Hardware Probes (drydock-probes)"]

    UI --> Agents
    UI --> Scanner
    UI --> Probes
    UI --> BYOK
    Agents --> BYOK
    Agents --> Scout
    Scout --> Scanner
    Scout --> Probes
    Scout --> Planner
    Planner --> Guardian
    Guardian --> PolicyGate
    PolicyGate -- "Approved + User Confirm" --> Executor
    PolicyGate -- "Rejected" --> Planner
    Executor --> Journal
    Executor --> Verifier
    Verifier -- "Regression Detected" --> Journal
```

## Workspace Crates and Dependency Graph

The Rust workspace separates pure data types, read-only inspection, mutating execution, LLM providers, and agent orchestration so safety invariants cannot be bypassed by UI code or model output.

```text
drydock-core
  ^-- drydock-scanner    (read-only disk tree and bloat matching)
  ^-- drydock-probes     (read-only OS, process, hardware, power-plan queries)
  ^-- drydock-byok       (OS credential vault and multi-provider LLM client)
  ^-- drydock-actions    (Policy Gate, quarantine, rollback journal, watchdog)
        ^-- drydock-agents (Scout, Planner, Guardian, Executor, Verifier)
              ^-- apps/desktop (Tauri v2 shell + React 19 UI)
```

- `crates/drydock-core`: Shared domain models (`ScanSummary`, `DiagnosticReport`, `ActionPlan`, `ActionStep`, `RiskTier`, `PolicyDecision`, `RollbackEntry`, `VerificationResult`), error enums, and serialization schemas. Zero OS side effects.
- `crates/drydock-scanner`: High-speed local disk traversal and bloat signature matching.
- `crates/drydock-probes`: Read-only collectors for CPU, RAM, GPU, thermals, running processes, startup entries, services, active power plans, and Game Mode state.
- `crates/drydock-actions`: The sole crate permitted to mutate the filesystem or OS configuration. Enforces the deterministic Policy Gate, writes the rollback journal before applying changes, manages `.drydock-quarantine`, and runs the Performance Mode process watchdog.
- `crates/drydock-byok`: Stores and retrieves API keys via OS-native credential vaults and implements a unified async completion and tool-calling trait across providers.
- `crates/drydock-agents`: Coordinates the five-stage pipeline (Scout -> Planner -> Guardian -> Executor -> Verifier) with structured JSON outputs, bounded retry loops, and human approval checkpoints.
- `crates/drydock-cli`: Zero-dependency command-line runner exposing read-only scans, diagnostics, bloat listings, Performance Mode previews, Policy Gate validation, quarantine listing, and journal inspection.
- `apps/desktop`: Tauri v2 desktop shell (planned in M5) with capability-scoped commands exposing only safe read probes, planning flows, explicit user approval, and rollback controls to the React 19 frontend.
- `apps/mobile`: Reserved for Phase 2 mobile targets (Android local scanner + optional Shizuku/ADB tuning, iOS Photos library cleaner + remote desktop companion).

## Multi-Agent Safety Pipeline

Drydock avoids letting a single LLM prompt inspect a machine and execute arbitrary shell commands. Each responsibility runs in an isolated role with explicit inputs and outputs:

1. **Scout (Read-Only):** Calls `drydock-scanner` and `drydock-probes` to assemble a compact telemetry snapshot (largest directories, verified cache signatures, high-memory background processes, active power plan). Never mutates state.
2. **Planner:** Takes the user's goal (for example, "reclaim 30 GB safely" or "prepare Windows for Call of Duty") and the Scout snapshot, then emits a typed `ActionPlan` containing ordered `ActionStep` items, estimated reclaimed bytes or expected performance effect, a risk tier, and explicit rollback metadata.
3. **Guardian (Independent AI Critique):** Runs a separate review prompt with no write tools. Inspects the `ActionPlan` against the user's stated goal, flags risky paths, unintended side effects, or missing revert steps, and can reject or downgrade steps back to the Planner.
4. **Deterministic Policy Gate (Non-Bypassable Rust Code):** Even if both Planner and Guardian approve, `drydock-actions` validates every step against hardcoded invariants (protected OS paths, user root folders, credential stores, mandatory rollback entry, static script safety rules for Tier 3). A rejected step never reaches the OS.
5. **User Approval Gate:** Presents plain-English explanations, reclaimed-space estimates, risk tiers, and exact diffs for Tier 1, Tier 2, and Tier 3 actions before execution begins.
6. **Transactional Executor and Watchdog:** Writes the pre-action snapshot to the rollback journal, moves removed files to Recycle Bin or timed quarantine, applies settings, and starts a process watchdog for temporary Performance Modes so settings revert when the game or target app exits.
7. **Verifier:** Re-runs targeted read-only probes after execution to confirm expected bytes were reclaimed, target settings took effect, and system health metrics did not regress. Automatically triggers rollback if a critical post-check fails.

## Fast Disk Scanner Design

Sending a raw listing of 500,000 paths to an LLM wastes API tokens and leaks private filenames. Drydock aggregates on-device first:

- **Arena-Allocated Tree:** Stores file and directory nodes in a flat contiguous vector referenced by compact `u32` indices, with interned extensions and a shared UTF-8 string arena to keep RAM usage low on laptops.
- **Platform-Native Fast Paths:**
  - Windows (NTFS): Direct `$MFT` parsing when running with elevation, falling back cleanly to parallel `GetFileInformationByHandleEx` (`FileIdBothDirectoryInfo`) without admin rights.
  - macOS (APFS): Batch attribute reads via `getattrlistbulk`, accounting for clones and space sharing.
  - Linux (ext4/btrfs/ZFS): Raw `getdents64` + `statx` with mount-boundary guards and `(dev, ino)` hardlink deduplication.
- **Local Bloat Signature Matcher:** Classifies known regenerable paths locally (browser caches, DirectX/NVIDIA/AMD shader caches, Windows Update leftovers, `node_modules`, Cargo `target`, Python venvs, Docker/WSL VHDX images, orphaned installers) before summarizing top candidates for the AI.
- **Drill-Down Tool Interface:** Exposes summary-level tools (`get_storage_overview`, `inspect_directory`, `find_known_caches`) so the LLM only inspects branches that matter to the user's request.

## BYOK and Privacy Architecture

- **No Drydock Cloud Backend:** Requests travel directly from the user's machine to the selected LLM endpoint.
- **OS-Native Credential Vaults:** API keys are stored only in Windows Credential Manager, macOS Keychain, or Linux Secret Service. Keys are never written to plain JSON, SQLite, logs, or frontend `localStorage`.
- **Provider Support:** Unified adapter trait supporting OpenAI, Anthropic, Google Gemini, OpenRouter, and local Ollama (for fully offline operation). Users can optionally assign a fast low-cost model to Scout/Guardian summaries and a stronger model to Planner.
- **Path Redaction Option:** Optional privacy mode replaces local usernames and sensitive folder names with deterministic tokens before leaving the device.

## Cross-Platform Expansion Plan

- **Phase 1 (Windows 11):** Complete NTFS scanner, Windows power-plan/Game Mode/startup/service probes, Restore Point integration, Recycle Bin and quarantine execution, process watchdog, and Tauri v2 desktop app.
- **Phase 1.5 (macOS and Linux):** Implement platform modules in `drydock-scanner`, `drydock-probes`, and `drydock-actions` behind shared traits.
- **Phase 2 (Android and iOS):** Reuse `drydock-core` and `drydock-byok`.
  - Android: Storage scanning via `MANAGE_EXTERNAL_STORAGE` (sideloaded/direct APK or justified Play distribution), plus optional Shizuku/ADB-over-Wi-Fi backend for deeper app-cache and performance tuning.
  - iOS: Respects the strict OS sandbox by offering Photos library cleanup (duplicates, large videos, blurry shots), user-selected Files folders, and a remote companion view to monitor and trigger approved actions on paired desktop devices.

## Related Documents

- [SAFETY_MODEL.md](SAFETY_MODEL.md)
- [ROADMAP.md](ROADMAP.md)
- [CONTRIBUTING.md](CONTRIBUTING.md)
- [Design Specification](docs/superpowers/specs/2026-12-29-drydock-design.md)
