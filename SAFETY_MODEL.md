# Safety Model

Drydock operates on a single non-negotiable rule: **AI proposes; deterministic Rust code enforces; the user approves; rollback is mandatory.**

Because storage cleanup and performance tuning can break an operating system if executed carelessly, no LLM output is ever passed directly to an unrestricted shell.

## Four Risk Tiers

Every `ActionStep` produced by the Planner carries an explicit `RiskTier`. The deterministic Policy Gate verifies the requested tier matches the actual operation and can upgrade (never downgrade) a step's tier.

| Tier | Name | Examples | Gate and Approval | Recovery |
|---|---|---|---|---|
| **Tier 0** | Read-Only | Disk scan, folder summary, process list, power-plan query, GPU/RAM/thermal readout | Auto-allowed, no mutation | None needed |
| **Tier 1** | Safe Reversible | Moving verified caches or build artifacts to Recycle Bin or quarantine, temporary power-plan switch, process priority bump | Single-click batch approval with byte estimate and plain-English reason | Instant restore from quarantine or previous power-plan GUID |
| **Tier 2** | Elevated System | Disabling startup entries, pausing non-essential services, Docker/WSL VHDX compaction, GPU shader cache rebuild, Windows registry toggles | Requires Windows Restore Point (or platform equivalent) when applicable, full before/after diff, and explicit per-item confirmation | Stored pre-change registry/service snapshot plus OS Restore Point |
| **Tier 3** | Guarded Custom Script | Opt-in power mode for bespoke user goals (for example, a custom game launch profile not covered by built-in actions) | Must pass static safety linter, include a paired undo script, show readable script + dry-run preview, and receive explicit human confirmation | Paired undo script logged in the rollback journal before execution |

## Deterministic Policy Gate

The Policy Gate in `drydock-actions` runs in compiled Rust code after Guardian review and before execution. Neither prompt injection inside filenames nor a mistaken LLM response can bypass it.

### Hardcoded Protected Path Denylist

The Policy Gate rejects any delete, move, truncate, or permission change targeting:

- Core OS directories: `C:\Windows`, `C:\Windows\System32`, `C:\Windows\SysWOW64`, `C:\Program Files`, `C:\Program Files (x86)` (except explicitly allowlisted cache subdirectories via typed actions), `/System`, `/usr`, `/bin`, `/sbin`, `/etc`, `/boot`, `/lib`, `/lib64`.
- Boot partitions, EFI system volumes, recovery partitions, and raw block devices (`\\.\PhysicalDrive*`, `/dev/sd*`, `/dev/nvme*`, `/dev/disk*`).
- Root wipes of personal user folders (`Desktop`, `Documents`, `Pictures`, `Videos`, `Music`, `Downloads`, `%USERPROFILE%`, `$HOME`) and cloud sync roots. Individual verified items inside `Downloads` require explicit user selection and go through Recycle Bin or quarantine.
- Credential, browser profile, and key stores (`.ssh`, `.gnupg`, `.aws`, OS keychains, password manager databases, browser saved-password files).
- Drydock's own rollback journal database, audit logs, and active `.drydock-quarantine` store.
- Symlink or junction targets that resolve outside an allowlisted path (all paths are canonicalized before evaluation to block traversal tricks).

### Static Guardrails for Tier 3 Custom Scripts

When a user opts into Tier 3 custom scripts, the script and its paired undo script are parsed and scanned before approval:

- Block commands that fetch and execute remote code (for example, piping `curl`, `wget`, or `Invoke-WebRequest` into a shell or `Invoke-Expression`).
- Block disk-formatting, partition-editing, boot-configuration, and raw registry-hive deletion commands.
- Block disabling OS security controls (Windows Defender, firewall, Gatekeeper, SIP, SELinux).
- Block scripts missing a non-empty, syntactically valid paired undo script.
- Block obfuscated or base64-encoded command invocations (`-EncodedCommand`, `FromBase64String` fed to execution).

## Deletion Contract: Quarantine and Recycle Bin

- Default deletion in Drydock is **never** permanent unlink.
- Tier 1 file removals either move files to the OS Recycle Bin or into Drydock's timed `.drydock-quarantine/<session-id>/` directory along with a manifest storing original path, size, timestamp, and file hash or metadata.
- Users can restore any quarantined batch with one click.
- Permanent purging happens only after the configured retention window (default: 7 days) or when the user explicitly clicks "Empty Quarantine" and confirms.
- A safeguard prevents Drydock from filling a nearly full drive during quarantine moves: if moving across volumes would exhaust free space, the Policy Gate instructs the user to use Recycle Bin or explicit per-item confirmation.

## Rollback Journal and Crash-Safe Watchdog

Every mutating session creates an entry in the local SQLite rollback journal and appends an immutable line to the JSONL audit log before changing the first byte or setting:

- **Pre-Action Snapshot:** Records active power-plan GUID, Game Mode state, original service startup types, original registry values, original process priorities, and original file paths.
- **Session States:** `planned` -> `approved` -> `applying` -> `active` (for Performance Modes) -> `verified` -> `reverted` (or `failed_reverted`).
- **Process Watchdog (Performance Modes):** For profiles like Gaming Mode, the watchdog monitors the target executable PID. When the process exits, Drydock automatically applies the recorded inverse operations and verifies the original settings are restored.
- **Crash Recovery on Startup:** If the PC loses power or Drydock crashes while a session is in `applying` or `active`, Drydock detects the unfinished journal entry on next launch and prompts the user to restore the baseline profile immediately (with one-click rollback).

## Prompt Injection Defense

Malicious or unusual filenames, folder names, and process command lines can contain text crafted to manipulate an LLM. Drydock mitigates this by:

- Treating all filesystem paths, metadata, and probe outputs strictly as untrusted data fields in structured JSON tool responses.
- Never giving the Scout or Guardian agents access to mutating tools.
- Enforcing the Policy Gate in Rust regardless of what text appears in the model's output.
- Rendering exact canonicalized file paths and command diffs in the approval drawer so users always see what will actually run.

## Secret Handling

- User API keys are kept solely in the OS credential vault and redacted from all diagnostic logs, JSONL audit records, crash reports, and UI screenshots/exports.
- Drydock never sends secrets, environment variables, or `.env` file contents to an LLM provider.
