//! Fast local-first disk scanner and bloat signature matcher for Drydock.
//!
//! This crate performs read-only filesystem inspection only.

pub mod arena;

pub use arena::{ArenaNode, ArenaTree, ExtId, NodeId};
