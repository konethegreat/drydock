//! Shared domain models, risk tiers, schemas, and error types for Drydock.
//!
//! This crate has zero filesystem, network, or OS mutation side effects.

pub mod action;
pub mod diagnostics;
pub mod error;
pub mod risk;
pub mod scan;

pub use action::{ActionKind, ActionPlan, ActionStep, PolicyDecision, PolicyViolation};
pub use diagnostics::{
    Bottleneck, BottleneckSeverity, DiagnosticReport, GameModeStatus, PowerPlanInfo, ProcessInfo,
    StartupEntry, SystemTelemetry,
};
pub use error::{DrydockError, DrydockResult};
pub use risk::RiskTier;
pub use scan::{
    BloatCategory, BloatMatch, DirectorySummary, ScanErrorCount, ScanSummary, VolumeStats,
};
