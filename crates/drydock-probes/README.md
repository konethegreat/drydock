# drydock-probes

Read-only OS, hardware, process, service, and power-plan diagnostic collectors.

## Responsibilities

- Collect CPU, RAM, GPU, disk free-space, and thermal telemetry snapshots.
- Enumerate running processes (memory/CPU usage, executable path, PID) and startup entries.
- Query Windows services state, active power-plan GUID (`powercfg` / Win32 APIs), and Game Mode settings (with macOS/Linux traits planned for M6).
- Produce structured `DiagnosticReport` outputs for the Scout agent and post-action Verifier checks.

## Boundaries

- **Side effects:** Read-only probes only. Cannot kill processes, change power plans, disable services, or modify registry keys.
- **Dependencies:** `drydock-core` plus OS read-only query APIs.

## Test Strategy (M2)

- Unit tests parsing sample OS probe outputs into typed `DiagnosticReport` structures.
- Windows integration smoke test verifying non-elevated probes return valid snapshots without panics or leaked handles.
