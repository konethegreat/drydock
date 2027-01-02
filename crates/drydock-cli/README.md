# drydock-cli

Zero-dependency command-line runner for inspecting storage, diagnosing bottlenecks, previewing reversible Performance Modes, and validating action plans against Drydock's deterministic Policy Gate.

## Status

Implemented and verified (Milestone M4).

## Commands

```text
drydock scan <path> [--top N] [--json]
drydock bloat <path> [--safe-only] [--json]
drydock diagnose [--top N] [--json]
drydock mode preview <gaming|dev|battery> [--game <exe>] [--json]
drydock check-policy <plan.json>
drydock quarantine list [--dir <path>]
drydock journal list [--db <path>]
drydock --help
```

## Build and Test

```text
cargo build -p drydock-cli
cargo test -p drydock-cli
```

## Safety

All current CLI subcommands are read-only or preview-only. No command mutates OS settings or deletes files.
