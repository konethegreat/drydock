# drydock-scanner

High-speed, local-first disk scanner and bloat signature matcher.

## Status

Implemented and verified (Milestone M1). Direct elevated NTFS `$MFT` parsing and macOS/Linux native bulk syscalls are queued as platform fast-path enhancements in later milestones.

## Modules

- `arena.rs`: `NodeId(u32)`, `ExtId(u16)`, UTF-8 boundary-safe `StringPool`, case-insensitive `ExtInterner`, and flat `ArenaTree` with bottom-up `rollup_sizes()` and `top_children()`.
- `bloat.rs`: `BloatRegistry` with 16 built-in rules covering GPU shader caches, browser caches, `node_modules`, Cargo `target` (guarded by sibling `Cargo.toml` check), Python `.venv`/`__pycache__`, `.gradle`, Windows Update download cache, exact `AppData/Local/Temp` suffix match, WSL/Docker `.vhdx`, and `.msi` installers.
- `walker.rs`: Level-by-level parallel `rayon` directory walker that skips symlinks, deduplicates hardlinks on Unix (`(dev, ino)`), counts non-fatal I/O errors without aborting, and produces `ScanOutput { tree, summary }`.
- `tools.rs`: Bounded read-only drill-down functions (`get_storage_overview`, `inspect_directory`, `find_known_caches`) capped at `MAX_DRILLDOWN_ITEMS = 50`.

## Boundaries

- **Side effects:** Read-only filesystem inspection only. Cannot delete, move, or alter files.
- **Verification:** `cargo test -p drydock-scanner` (13 unit and `tempfile` integration tests passing).
