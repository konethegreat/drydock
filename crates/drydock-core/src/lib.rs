//! Shared domain models, risk tiers, schemas, and error types for Drydock.
//!
//! This crate has zero filesystem, network, or OS mutation side effects.

pub mod action;
pub mod agent;
pub mod diagnostics;
pub mod error;
pub mod risk;
pub mod rollback;
pub mod scan;
pub mod schema;

pub use action::{ActionKind, ActionPlan, ActionStep, PolicyDecision, PolicyViolation};
pub use agent::{
    AgentRole, GuardianVerdict, PerformanceModeKind, VerificationCheck, VerificationResult,
};
pub use diagnostics::{
    Bottleneck, BottleneckSeverity, DiagnosticReport, GameModeStatus, PowerPlanInfo, ProcessInfo,
    StartupEntry, SystemTelemetry,
};
pub use error::{DrydockError, DrydockResult};
pub use risk::RiskTier;
pub use rollback::{AuditEvent, RollbackEntry, RollbackOperation, SessionState};
pub use scan::{
    BloatCategory, BloatMatch, DirectorySummary, ScanErrorCount, ScanSummary, VolumeStats,
};
