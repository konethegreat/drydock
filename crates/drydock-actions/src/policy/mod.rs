//! Deterministic Policy Gate enforcing non-bypassable safety invariants.

pub mod paths;
pub mod script_linter;

pub use paths::{check_path_allowed, normalize_for_match, resolve_canonical_path, PathRejection};
pub use script_linter::{lint_custom_script, ScriptViolation};
