//! Deterministic Policy Gate, quarantine, rollback journal, and watchdog for Drydock.
//!
//! This is the sole crate permitted to mutate files or OS configuration.

pub mod journal;
pub mod policy;
pub mod quarantine;

pub use journal::{redact_secrets, RollbackJournal};
pub use policy::{
    check_path_allowed, lint_custom_script, normalize_for_match, resolve_canonical_path,
    PathRejection, PolicyGate, ScriptViolation,
};
pub use quarantine::{QuarantineManager, QuarantineManifest, DEFAULT_RETENTION_DAYS};
