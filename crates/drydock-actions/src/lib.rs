//! Deterministic Policy Gate, quarantine, rollback journal, and watchdog for Drydock.
//!
//! This is the sole crate permitted to mutate files or OS configuration.

pub mod executor;
pub mod journal;
pub mod modes;
pub mod policy;
pub mod quarantine;
pub mod watchdog;

pub use executor::{ActionExecutor, ExecutionReport, SystemBackend, WindowsSystemBackend};
pub use journal::{redact_secrets, RollbackJournal};
pub use modes::{
    build_battery_saver_plan, build_dev_cleanup_plan, build_gaming_mode_plan, build_mode_plan,
    WINDOWS_BALANCED_GUID, WINDOWS_HIGH_PERF_GUID, WINDOWS_POWER_SAVER_GUID,
};
pub use policy::{
    check_path_allowed, lint_custom_script, normalize_for_match, resolve_canonical_path,
    PathRejection, PolicyGate, ScriptViolation,
};
pub use quarantine::{QuarantineManager, QuarantineManifest, DEFAULT_RETENTION_DAYS};
pub use watchdog::{is_pid_alive, wait_and_revert, WatchdogOutcome};
