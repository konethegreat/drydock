//! Deterministic Policy Gate enforcing non-bypassable safety invariants.

pub mod paths;

pub use paths::{check_path_allowed, normalize_for_match, resolve_canonical_path, PathRejection};
