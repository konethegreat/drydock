# Drydock Design Specification

- **Date:** 2026-12-29
- **Status:** Proposed (PR #1 awaiting owner review)
- **Repository:** `konethegreat/drydock`
- **Primary Platform (v1):** Windows 11 desktop (cross-platform Rust core prepared for macOS and Linux)

## 1. Intent and Why

Storage fills up constantly across devices, and existing "cleaner" utilities fail because they rely on static file patterns, questionable registry tweaks, and upsell banners. In practice, giving an AI tool direct visibility into a machine works much better: it can trace *why* disk space disappeared, inspect what is slowing down a workload, clean up real waste safely, and apply goal-specific settings (for example, configuring a machine to play Call of Duty in a tuned gaming profile and restoring normal settings afterward).

Drydock turns that workflow into a dedicated, bring-your-own-key (BYOK) application with zero middleman server and strict safety enforcement.

## 2. Target Audience Strategy

Attempting to cater equally to every possible user from day one dilutes product quality and misses the core goal. Therefore:

- **Primary v1 Users:** Power users, gamers, and developers on Windows 11 who want real storage recovery (build artifacts, shader caches, Docker/WSL images, orphaned installers), accurate hardware/process diagnostics, and reversible workload modes.
- **Usability for Everyone (Progressive Disclosure):** Present clear, plain-English summaries, byte estimates, risk tier badges, and one-click safe approvals on the surface so less-technical users can operate Drydock safely without reading scripts, while keeping full diffs, canonical paths, Policy Gate checks, and Tier 3 custom scripts one click underneath.

## 3. Goals, Non-Goals, and Anti-Goals

### Goals
- Fast, local-first disk scanning and bloat classification that keeps raw file listings on-device and minimizes API token spend.
- Compact hardware, OS, process, startup, and power-plan diagnostic probes.
- Multi-agent oversight separating Scout (read-only), Planner (typed plan), Guardian (independent AI review), Deterministic Policy Gate (Rust invariants), Executor + Process Watchdog, and Verifier.
- Mandatory rollback journal and Recycle Bin / timed quarantine deletion model.
- Built-in reversible Performance Modes (Gaming Mode, Dev Cleanup, Battery Saver) with automatic revert on target process exit and crash recovery on restart.
- BYOK multi-provider LLM client (OpenAI, Anthropic, Google Gemini, OpenRouter, local Ollama) with API keys stored solely in OS credential vaults.

### Non-Goals (v1)
- No cloud backend, user accounts, subscriptions, or telemetry servers operated by Drydock.
- No driver updater, antivirus replacement, or generic "registry cleaner" gimmicks.
- No simultaneous Android/iOS build in v1 (scoped to Phase 2).
- No unrestricted autonomous shell execution without Policy Gate checks and user approval.

### Anti-Goals (Failure Modes to Prevent)
- **Unreliable or destructive tweaks:** A tool that breaks Windows, deletes personal files, or forgets to revert a temporary gaming tweak fails even if its AI looks smart.
- **Bloatware utility:** A diagnostic tool that consumes hundreds of MB of background RAM contradicts its own purpose.
- **Token-burning scans:** Dumping raw listings of 500,000 file paths to a cloud LLM wastes user money and leaks private filenames.
- **Security theater:** Letting a prompt alone enforce safety rules without compiled Rust guardrails.

## 4. Platform Constraints Discovered During Research

- **Desktop (Windows, macOS, Linux):** Full filesystem inspection, process/service diagnostics, and reversible performance profiles are feasible. Fast native scanning uses NTFS `$MFT` (with non-elevated `GetFileInformationByHandleEx` fallback) on Windows, `getattrlistbulk` on macOS, and `getdents64` + `statx` on Linux.
- **Android (Phase 2):** Deep scanning shared storage requires `MANAGE_EXTERNAL_STORAGE` (strict Play Store review or direct APK sideloading). Clearing other apps' caches or modifying deeper gaming flags requires Shizuku or ADB over Wi-Fi.
- **iOS (Phase 2):** Strict OS sandboxing blocks third-party apps from scanning the filesystem, clearing other apps' caches, or toggling OS performance modes. An iOS app is limited to Photos library cleanup, user-picked Files folders, and acting as a remote companion for paired desktop machines.

## 5. Approaches Evaluated

### Approach A (Selected): Desktop-First Rust Core + Tauri v2 App
- **Structure:** Six modular Rust crates (`drydock-core`, `drydock-scanner`, `drydock-probes`, `drydock-actions`, `drydock-byok`, `drydock-agents`) paired with a Tauri v2 + React 19 + TypeScript + Tailwind desktop shell (`apps/desktop`).
- **Pros:** Low RAM footprint and small native binary; isolates all mutations inside `drydock-actions` where the Policy Gate cannot be bypassed; lets us prove safety and reliability on Windows first while reusing the core crates for macOS, Linux, optional MCP exposure, and Phase 2 mobile.
- **Tradeoffs:** Mobile arrives in Phase 2 instead of Day 1.

### Approach B (Rejected): Desktop + Mobile Simultaneously from Day 1
- **Structure:** Ship Windows, macOS, Linux, Android, and iOS together from the start.
- **Why rejected:** Forces compromises around iOS sandboxing and Android Play permissions before the core diagnostic and rollback engine works reliably on even one OS.

### Approach C (Rejected): CLI + MCP Server Only First
- **Structure:** Skip the desktop UI entirely until Phase 2 and rely on existing AI desktop clients.
- **Why rejected:** Fails to deliver the standalone BYOK app experience, visual storage mapping, one-click Performance Mode toggles, and accessible approval/rollback UI requested by the user. Note: exposing an optional `drydock-mcp` adapter remains a clean M6 addition because the core crates are decoupled from Tauri.

## 6. Key Design Decisions Made

- **Name:** Drydock (`konethegreat/drydock`).
- **Multi-Agent + Deterministic Oversight:** Combine independent AI critique (Guardian) with hardcoded Rust enforcement (Policy Gate) so reliability does not depend on any single LLM prompt.
- **Four Risk Tiers:** Tier 0 (read-only auto), Tier 1 (safe reversible batch approve), Tier 2 (elevated system with Restore Point + explicit diff), Tier 3 (opt-in guarded custom script with static linter + mandatory paired undo script).
- **Quarantine Default:** Never permanently unlink files by default; use Recycle Bin or timed `.drydock-quarantine`.
- **Sequential Builds:** Develop and verify one milestone at a time on the 11.4 GB RAM workstation.

## 7. Left Open for Milestone M1

- Exact crate versions to pin when generating `Cargo.toml` (`rayon`, `rusqlite`, `keyring`, `reqwest`, `serde`, `schemars`, `trash`).
- Whether `$MFT` parsing ships in M1.1 directly or right after the non-elevated parallel `GetFileInformationByHandleEx` walker establishes the baseline test harness.
- Exact default retention window for `.drydock-quarantine` (currently proposed at 7 days) and per-volume free-space safety threshold.
- Visual design system and treemap rendering library for M5 (`apps/desktop`).
