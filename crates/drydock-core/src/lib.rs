//! Shared domain models, risk tiers, schemas, and error types for Drydock.
//!
//! This crate has zero filesystem, network, or OS mutation side effects.

pub mod action;
pub mod error;
pub mod risk;

pub use action::{ActionKind, ActionPlan, ActionStep, PolicyDecision, PolicyViolation};
pub use error::{DrydockError, DrydockResult};
pub use risk::RiskTier;
