//! Read-only OS, hardware, process, startup, and power-plan probes for Drydock.
//!
//! This crate performs read-only inspection and never mutates system state.

pub mod telemetry;

pub use telemetry::{collect_system_telemetry, collect_top_processes, sort_processes_by_memory};
