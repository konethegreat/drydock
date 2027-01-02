//! Fast local-first disk scanner and bloat signature matcher for Drydock.
//!
//! This crate performs read-only filesystem inspection only.

pub mod arena;
pub mod bloat;
pub mod walker;

pub use arena::{ArenaNode, ArenaTree, ExtId, NodeId};
pub use bloat::{BloatRegistry, BloatRule, MatchPattern};
pub use walker::{scan_directory, ScanOptions, ScanOutput};
