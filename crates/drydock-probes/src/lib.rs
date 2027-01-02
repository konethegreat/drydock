//! Read-only OS, hardware, process, startup, and power-plan probes for Drydock.
//!
//! This crate performs read-only inspection and never mutates system state.

pub mod bottlenecks;
pub mod power;
pub mod telemetry;

pub use bottlenecks::{
    detect_bottlenecks, DiagnosticCollector, DISK_CRITICAL_FREE_RATIO, DISK_WARNING_FREE_RATIO,
    HEAVY_PROCESS_BYTES, RAM_WARNING_RATIO,
};
pub use power::{
    collect_game_mode_status, collect_power_plans, collect_startup_entries,
    parse_active_power_guid, parse_game_mode_reg, parse_powercfg_list, parse_reg_run_entries,
};
pub use telemetry::{collect_system_telemetry, collect_top_processes, sort_processes_by_memory};
