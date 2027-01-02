# Drydock

AI-powered storage recovery, device diagnostics, and reversible performance tuning with multi-agent safety verification.

## Why Drydock Exists

Traditional disk cleaners and PC optimizers rely on static rules, registry myths, and aggressive upsells. When you ask an AI tool that can actually inspect your machine, it does something far more useful: it traces why storage is disappearing, spots real resource bottlenecks, removes safe waste, and configures the OS for a specific goal (such as launching a game in a tuned profile and restoring normal settings afterward).

Drydock packages that workflow into a native, bring-your-own-key (BYOK) application where every change is verified by multiple safeguards and backed by a mandatory rollback journal.

## Product Focus

- **v1 Target Audience:** Power users, gamers, and developers on Windows 11 first, built on a cross-platform Rust core ready for macOS and Linux.
- **Progressive Disclosure:** Everyday users get clear, one-click safe actions up front. Power users can inspect every scan result, safety check, diff, and rollback entry underneath.
- **Phase 2 Mobile:** Android storage analysis (with optional Shizuku or ADB tuning) and an iOS companion (Photos library cleanup plus remote control for desktop machines).

## Core Capabilities

1. **Fast Local Disk Mapping and Bloat Detection:** Scans drives locally using native OS APIs and an arena-allocated tree, keeping raw file listings on-device and summarizing known caches, build outputs, shader caches, WSL/Docker disk images, and orphaned installers.
2. **Hardware and OS Diagnostic Probes:** Collects compact telemetry for processes, startup entries, services, GPU/thermals, power plans, and memory pressure.
3. **Reversible Performance Modes:** Applies workload profiles (Gaming Mode, Dev Cleanup, Battery Saver) and runs a process watchdog that reverts system settings automatically when the target application exits or after an unexpected crash.
4. **Multi-Agent Safety Pipeline:** Separates observation (Scout), planning (Planner), independent AI review (Guardian), non-bypassable Rust invariant enforcement (Policy Gate), transactional execution (Executor), and post-action verification (Verifier).
5. **Bring Your Own Key (BYOK):** Connects directly from your device to OpenAI, Anthropic, Google Gemini, OpenRouter, or local Ollama. API keys live exclusively in the OS credential vault.

## Repository Layout

```text
.
|-- apps/
|   |-- desktop/               # Tauri v2 + React 19 + TypeScript + Tailwind desktop app
|   `-- mobile/                # Phase 2 mobile targets (Android + iOS companion)
|-- crates/
|   |-- drydock-core/          # Shared types, schemas, error types, and risk tier model
|   |-- drydock-scanner/       # Fast cross-platform disk scanner and bloat signature matcher
|   |-- drydock-probes/        # Read-only OS, hardware, process, and power-plan probes
|   |-- drydock-actions/       # Policy Gate, quarantine, rollback journal, and watchdog
|   |-- drydock-byok/          # OS keyring storage, path redactor, and multi-provider LLM client
|   |-- drydock-agents/        # Scout, Planner, Guardian, Executor, and Verifier orchestration
|   `-- drydock-cli/           # Command-line runner for scan, bloat, diagnose, and policy checks
|-- docs/
|   `-- superpowers/specs/     # Formal design specification
|-- ARCHITECTURE.md            # System architecture, crate graph, and data flow
|-- SAFETY_MODEL.md            # Risk tiers, Policy Gate denylist, and rollback contract
|-- ROADMAP.md                 # Milestones M0 through M6 and verification criteria
|-- CONTRIBUTING.md            # Local setup, sequential build discipline, and review rules
|-- AGENTS.md                  # AgentOS fleet and Drydock repository rules
|-- CLAUDE.md                  # Claude Code instructions
`-- GEMINI.md                  # Antigravity / Gemini instructions
```

## Tech Stack

- **Core Engine:** Rust (Cargo workspace)
- **Desktop Shell:** Tauri v2
- **Frontend:** React 19, TypeScript, Tailwind CSS
- **Local State:** SQLite rollback journal + JSONL audit log (no cloud backend)
- **Secret Storage:** OS-native credential vaults (Windows Credential Manager, macOS Keychain, Linux Secret Service)

## Documentation

- [ARCHITECTURE.md](ARCHITECTURE.md): crate boundaries, multi-agent flow, disk scanner, BYOK privacy model, and cross-platform plan.
- [SAFETY_MODEL.md](SAFETY_MODEL.md): four risk tiers, hardcoded protected path denylist, quarantine, and crash-safe rollback.
- [ROADMAP.md](ROADMAP.md): milestones M0 through M6 with concrete test and verification gates.
- [CONTRIBUTING.md](CONTRIBUTING.md): prerequisites, RAM-conscious build rules, and safety review checklist.
- [Design Specification](docs/superpowers/specs/2026-12-29-drydock-design.md): intent, constraints, approaches evaluated, and decisions made.

## Quick Start (CLI)

Build and test the Rust workspace (7 crates, 97 passing tests):

```powershell
cargo test --workspace
cargo run -p drydock-cli -- --help
cargo run -p drydock-cli -- diagnose --top 5
cargo run -p drydock-cli -- bloat "C:\path\to\project" --safe-only
cargo run -p drydock-cli -- mode preview gaming --game cod.exe
```

## Status

Milestones M1 through M4 complete (`drydock-core`, `drydock-scanner`, `drydock-probes`, `drydock-actions`, `drydock-byok`, `drydock-agents`, and `drydock-cli` implemented with 97 passing tests). Next up: Milestone M5 (`apps/desktop` Tauri v2 + React 19 + TypeScript + Tailwind UI).

## License

MIT License. See [LICENSE](LICENSE).
