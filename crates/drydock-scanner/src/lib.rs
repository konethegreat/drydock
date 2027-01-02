//! Fast local-first disk scanner and bloat signature matcher for Drydock.
//!
//! This crate performs read-only filesystem inspection only.

pub mod arena;
pub mod bloat;
pub mod tools;
pub mod walker;

pub use arena::{ArenaNode, ArenaTree, ExtId, NodeId};
pub use bloat::{BloatRegistry, BloatRule, MatchPattern};
pub use tools::{find_known_caches, get_storage_overview, inspect_directory, MAX_DRILLDOWN_ITEMS};
pub use walker::{scan_directory, ScanOptions, ScanOutput};
