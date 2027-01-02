# drydock-probes

Read-only OS, hardware, process, startup, and power-plan diagnostic collectors.

## Status

Implemented and verified (Milestone M2).

## Modules

- `telemetry.rs`: `sysinfo 0.33` collectors for OS info, CPU, RAM, mounted volumes, and top N processes sorted descending by resident memory.
- `power.rs`: Pure parsers and Windows read-only probes for `powercfg /list`, `powercfg /getactivescheme`, Game Mode (`HKCU\Software\Microsoft\GameBar`), and HKCU/HKLM `Run` startup entries with cross-platform fallbacks.
- `bottlenecks.rs`: Deterministic `detect_bottlenecks()` rules (critical/low disk space, high RAM pressure, active Power Saver plan, heavy memory processes) and `DiagnosticCollector::collect()`.

## Boundaries

- **Side effects:** Read-only probes only. Cannot kill processes, change power plans, disable services, or modify registry keys.
- **Verification:** `cargo test -p drydock-probes` (8 unit and live non-elevated smoke tests passing).
