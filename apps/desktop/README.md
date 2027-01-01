# Drydock Desktop App

Tauri v2 desktop application with a React 19, TypeScript, and Tailwind CSS frontend.

## Responsibilities

- Expose a capability-scoped Tauri command surface connecting the UI to `drydock-scanner`, `drydock-probes`, `drydock-agents`, `drydock-actions`, and `drydock-byok`.
- Deliver progressive disclosure across six primary views (planned in Milestone M5):
  - **Storage Overview:** Interactive treemap/sunburst drill-down and verified bloat categories.
  - **Diagnostics:** Running processes, startup items, power plan, thermals, and detected bottlenecks.
  - **Performance Modes:** One-click Gaming Mode, Dev Cleanup, and Battery Saver with live watchdog status.
  - **Approval Drawer:** Scout findings, Planner steps, Guardian verdict, Policy Gate checkmarks, exact canonical paths, and before/after diffs.
  - **Rollback History:** Session timeline, quarantine browser, and one-click restore.
  - **BYOK Settings:** Provider selection, per-agent model routing, OS keyring status, and path redaction toggle.

## Boundaries

- The web frontend runs sandboxed and has zero direct shell, filesystem, or keyring access.
- Every mutating command requires an explicit approval payload produced after Policy Gate validation.

## Planned Verification (M5)

- `npm run build` and `tsc --noEmit` (sequential, before Cargo checks).
- `cargo check` inside `apps/desktop/src-tauri`.
- End-to-end Windows 11 smoke test covering scan, plan, review, quarantine, restore, and Gaming Mode revert.
