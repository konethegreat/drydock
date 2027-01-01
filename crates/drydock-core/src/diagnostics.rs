//! System telemetry, process, power-plan, and bottleneck report models.

use crate::scan::VolumeStats;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Snapshot of a single running process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
    pub exe_path: Option<String>,
}

/// Startup entry discovered from OS autostart locations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    pub source: String,
    pub enabled: bool,
}

/// OS power scheme discovered via `powercfg` or equivalent APIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PowerPlanInfo {
    pub guid: String,
    pub name: String,
    pub is_active: bool,
}

/// Observed state of OS Game Mode settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameModeStatus {
    Enabled,
    Disabled,
    Unsupported,
    Unknown,
}

/// Core hardware and resource utilization snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SystemTelemetry {
    pub os_name: String,
    pub os_version: String,
    pub cpu_brand: String,
    pub logical_cores: usize,
    pub cpu_usage_percent: f32,
    pub total_memory_bytes: u64,
    pub used_memory_bytes: u64,
    pub available_memory_bytes: u64,
    pub volumes: Vec<VolumeStats>,
}

impl SystemTelemetry {
    /// Fraction of RAM currently in use in `[0.0, 1.0]`.
    pub fn memory_used_ratio(&self) -> f64 {
        if self.total_memory_bytes == 0 {
            return 0.0;
        }
        (self.used_memory_bytes as f64) / (self.total_memory_bytes as f64)
    }
}

/// Severity rating for a detected device bottleneck.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BottleneckSeverity {
    Info,
    Warning,
    Critical,
}

/// Actionable bottleneck identified deterministically from probes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Bottleneck {
    pub code: String,
    pub severity: BottleneckSeverity,
    pub title: String,
    pub detail: String,
    pub recommendation: String,
}

/// Full read-only diagnostic snapshot fed to Scout and Verifier agents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DiagnosticReport {
    pub collected_at: DateTime<Utc>,
    pub telemetry: SystemTelemetry,
    pub top_processes: Vec<ProcessInfo>,
    pub startup_entries: Vec<StartupEntry>,
    pub power_plans: Vec<PowerPlanInfo>,
    pub game_mode: GameModeStatus,
    pub bottlenecks: Vec<Bottleneck>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_ratio_handles_normal_and_zero_totals() {
        let mut telemetry = SystemTelemetry {
            os_name: "Windows".to_string(),
            os_version: "11".to_string(),
            cpu_brand: "Test CPU".to_string(),
            logical_cores: 8,
            cpu_usage_percent: 12.5,
            total_memory_bytes: 16_000,
            used_memory_bytes: 12_000,
            available_memory_bytes: 4_000,
            volumes: vec![],
        };
        assert!((telemetry.memory_used_ratio() - 0.75).abs() < 1e-9);
        telemetry.total_memory_bytes = 0;
        assert_eq!(telemetry.memory_used_ratio(), 0.0);
    }

    #[test]
    fn diagnostic_report_round_trips_json() {
        let report = DiagnosticReport {
            collected_at: DateTime::from_timestamp(1_767_000_000, 0).unwrap(),
            telemetry: SystemTelemetry {
                os_name: "Windows".to_string(),
                os_version: "11".to_string(),
                cpu_brand: "Test CPU".to_string(),
                logical_cores: 8,
                cpu_usage_percent: 10.0,
                total_memory_bytes: 16_000,
                used_memory_bytes: 8_000,
                available_memory_bytes: 8_000,
                volumes: vec![],
            },
            top_processes: vec![ProcessInfo {
                pid: 42,
                name: "game.exe".to_string(),
                memory_bytes: 2_048,
                cpu_percent: 33.5,
                exe_path: Some("C:\\Games\\game.exe".to_string()),
            }],
            startup_entries: vec![],
            power_plans: vec![PowerPlanInfo {
                guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
                name: "Balanced".to_string(),
                is_active: true,
            }],
            game_mode: GameModeStatus::Enabled,
            bottlenecks: vec![Bottleneck {
                code: "low_disk".to_string(),
                severity: BottleneckSeverity::Warning,
                title: "Low free disk space".to_string(),
                detail: "C:\\ has 8% free".to_string(),
                recommendation: "Run bloat scan".to_string(),
            }],
        };
        let json = serde_json::to_string(&report).unwrap();
        let parsed: DiagnosticReport = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, report);
    }
}
