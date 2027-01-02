//! Deterministic bottleneck detection and full diagnostic report collection.

use crate::power::{collect_game_mode_status, collect_power_plans, collect_startup_entries};
use crate::telemetry::{collect_system_telemetry, collect_top_processes};
use chrono::Utc;
use drydock_core::{
    Bottleneck, BottleneckSeverity, DiagnosticReport, PowerPlanInfo, ProcessInfo, SystemTelemetry,
};

/// Memory threshold (ratio of total RAM) triggering a warning.
pub const RAM_WARNING_RATIO: f64 = 0.85;
/// Free disk ratio triggering a warning.
pub const DISK_WARNING_FREE_RATIO: f64 = 0.10;
/// Free disk ratio triggering a critical alert.
pub const DISK_CRITICAL_FREE_RATIO: f64 = 0.05;
/// Single process RSS threshold (bytes) flagged as heavy memory usage (2 GiB).
pub const HEAVY_PROCESS_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Evaluates collected telemetry deterministically and returns actionable bottlenecks.
pub fn detect_bottlenecks(
    telemetry: &SystemTelemetry,
    top_processes: &[ProcessInfo],
    power_plans: &[PowerPlanInfo],
) -> Vec<Bottleneck> {
    let mut findings = Vec::new();

    for vol in &telemetry.volumes {
        if vol.total_bytes == 0 {
            continue;
        }
        let free = vol.free_ratio();
        if free < DISK_CRITICAL_FREE_RATIO {
            findings.push(Bottleneck {
                code: "critical_disk_space".to_string(),
                severity: BottleneckSeverity::Critical,
                title: format!("Critically low free space on {}", vol.mount_point),
                detail: format!("{:.1}% free space remaining", free * 100.0),
                recommendation: "Run a storage scan and quarantine verified caches or build output."
                    .to_string(),
            });
        } else if free < DISK_WARNING_FREE_RATIO {
            findings.push(Bottleneck {
                code: "low_disk_space".to_string(),
                severity: BottleneckSeverity::Warning,
                title: format!("Low free space on {}", vol.mount_point),
                detail: format!("{:.1}% free space remaining", free * 100.0),
                recommendation: "Inspect top directories and reclaim regenerable caches."
                    .to_string(),
            });
        }
    }

    let ram_ratio = telemetry.memory_used_ratio();
    if ram_ratio >= RAM_WARNING_RATIO {
        findings.push(Bottleneck {
            code: "high_memory_pressure".to_string(),
            severity: BottleneckSeverity::Warning,
            title: "High memory pressure".to_string(),
            detail: format!(
                "{:.1}% of physical RAM is currently in use",
                ram_ratio * 100.0
            ),
            recommendation:
                "Review heavy background processes before launching demanding workloads."
                    .to_string(),
        });
    }

    if let Some(active) = power_plans.iter().find(|p| p.is_active) {
        if active.name.to_ascii_lowercase().contains("power saver") {
            findings.push(Bottleneck {
                code: "power_saver_active".to_string(),
                severity: BottleneckSeverity::Info,
                title: "Power Saver plan is active".to_string(),
                detail: format!("Active scheme: {} ({})", active.name, active.guid),
                recommendation:
                    "Switch to Balanced or High Performance during gaming or heavy builds."
                        .to_string(),
            });
        }
    }

    for proc_info in top_processes {
        if proc_info.memory_bytes >= HEAVY_PROCESS_BYTES {
            let gib = proc_info.memory_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            findings.push(Bottleneck {
                code: "heavy_memory_process".to_string(),
                severity: BottleneckSeverity::Info,
                title: format!("{} is using {:.2} GiB RAM", proc_info.name, gib),
                detail: format!("PID {}", proc_info.pid),
                recommendation: "Close if idle before enabling Gaming Mode.".to_string(),
            });
        }
    }

    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.code.cmp(&b.code))
    });
    findings
}

/// Read-only collector assembling a complete `DiagnosticReport`.
#[derive(Debug, Default)]
pub struct DiagnosticCollector {
    pub top_process_limit: usize,
}

impl DiagnosticCollector {
    /// Creates a collector returning up to `top_process_limit` top memory consumers.
    pub fn new(top_process_limit: usize) -> Self {
        Self {
            top_process_limit: top_process_limit.clamp(1, 50),
        }
    }

    /// Runs all read-only probes and computes deterministic bottleneck findings.
    pub fn collect(&self) -> DiagnosticReport {
        let telemetry = collect_system_telemetry();
        let top_processes = collect_top_processes(self.top_process_limit);
        let startup_entries = collect_startup_entries();
        let power_plans = collect_power_plans();
        let game_mode = collect_game_mode_status();
        let bottlenecks = detect_bottlenecks(&telemetry, &top_processes, &power_plans);

        DiagnosticReport {
            collected_at: Utc::now(),
            telemetry,
            top_processes,
            startup_entries,
            power_plans,
            game_mode,
            bottlenecks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drydock_core::VolumeStats;

    fn sample_telemetry(free_bytes: u64, used_mem: u64) -> SystemTelemetry {
        SystemTelemetry {
            os_name: "Windows".to_string(),
            os_version: "11".to_string(),
            cpu_brand: "Test".to_string(),
            logical_cores: 8,
            cpu_usage_percent: 20.0,
            total_memory_bytes: 100,
            used_memory_bytes: used_mem,
            available_memory_bytes: 100 - used_mem,
            volumes: vec![VolumeStats {
                mount_point: "C:\\".to_string(),
                label: "OS".to_string(),
                file_system: "NTFS".to_string(),
                total_bytes: 100,
                available_bytes: free_bytes,
            }],
        }
    }

    #[test]
    fn flags_critical_disk_ram_power_saver_and_heavy_process() {
        let telemetry = sample_telemetry(3, 90);
        let procs = vec![ProcessInfo {
            pid: 99,
            name: "browser.exe".to_string(),
            memory_bytes: HEAVY_PROCESS_BYTES + 1024,
            cpu_percent: 5.0,
            exe_path: None,
        }];
        let plans = vec![PowerPlanInfo {
            guid: "a1841308-3541-4fab-bc81-f71556f20b4a".to_string(),
            name: "Power saver".to_string(),
            is_active: true,
        }];
        let found = detect_bottlenecks(&telemetry, &procs, &plans);
        assert_eq!(found[0].code, "critical_disk_space");
        assert_eq!(found[0].severity, BottleneckSeverity::Critical);
        let codes: Vec<&str> = found.iter().map(|b| b.code.as_str()).collect();
        assert!(codes.contains(&"high_memory_pressure"));
        assert!(codes.contains(&"power_saver_active"));
        assert!(codes.contains(&"heavy_memory_process"));
    }

    #[test]
    fn reports_no_bottlenecks_on_healthy_system() {
        let telemetry = sample_telemetry(50, 40);
        let plans = vec![PowerPlanInfo {
            guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            name: "Balanced".to_string(),
            is_active: true,
        }];
        assert!(detect_bottlenecks(&telemetry, &[], &plans).is_empty());
    }
}
