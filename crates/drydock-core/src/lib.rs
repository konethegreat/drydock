//! Shared domain models, risk tiers, schemas, and error types for Drydock.
//!
//! This crate has zero filesystem, network, or OS mutation side effects.

pub mod error;

pub use error::{DrydockError, DrydockResult};
