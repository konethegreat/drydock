//! Read-only hardware, volume, and process telemetry collectors using `sysinfo`.

use drydock_core::{ProcessInfo, SystemTelemetry, VolumeStats};
use sysinfo::{Disks, System};

/// Collects a read-only snapshot of OS, CPU, RAM, and mounted volume usage.
pub fn collect_system_telemetry() -> SystemTelemetry {
    let mut sys = System::new();
    sys.refresh_cpu_all();
    sys.refresh_memory();

    let disks = Disks::new_with_refreshed_list();
    let volumes = disks
        .list()
        .iter()
        .map(|d| VolumeStats {
            mount_point: d.mount_point().to_string_lossy().into_owned(),
            label: d.name().to_string_lossy().into_owned(),
            file_system: d.file_system().to_string_lossy().into_owned(),
            total_bytes: d.total_space(),
            available_bytes: d.available_space(),
        })
        .collect();

    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().to_string())
        .unwrap_or_default();

    SystemTelemetry {
        os_name: System::name().unwrap_or_else(|| std::env::consts::OS.to_string()),
        os_version: System::os_version().unwrap_or_default(),
        cpu_brand,
        logical_cores: sys.cpus().len(),
        cpu_usage_percent: sys.global_cpu_usage(),
        total_memory_bytes: sys.total_memory(),
        used_memory_bytes: sys.used_memory(),
        available_memory_bytes: sys.available_memory(),
        volumes,
    }
}

/// Returns up to `limit` running processes sorted descending by resident memory usage.
pub fn collect_top_processes(limit: usize) -> Vec<ProcessInfo> {
    let cap = limit.clamp(1, 100);
    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);

    let mut procs: Vec<ProcessInfo> = sys
        .processes()
        .iter()
        .map(|(pid, proc_info)| ProcessInfo {
            pid: pid.as_u32(),
            name: proc_info.name().to_string_lossy().into_owned(),
            memory_bytes: proc_info.memory(),
            cpu_percent: proc_info.cpu_usage(),
            exe_path: proc_info.exe().map(|p| p.to_string_lossy().into_owned()),
        })
        .collect();

    sort_processes_by_memory(&mut procs, cap);
    procs
}

/// Sorts processes descending by memory bytes, then name, and truncates to `limit`.
pub fn sort_processes_by_memory(processes: &mut Vec<ProcessInfo>, limit: usize) {
    processes.sort_by(|a, b| {
        b.memory_bytes
            .cmp(&a.memory_bytes)
            .then_with(|| a.name.cmp(&b.name))
    });
    processes.truncate(limit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_and_caps_processes_by_memory_descending() {
        let mut procs = vec![
            ProcessInfo {
                pid: 1,
                name: "small".to_string(),
                memory_bytes: 100,
                cpu_percent: 1.0,
                exe_path: None,
            },
            ProcessInfo {
                pid: 2,
                name: "large".to_string(),
                memory_bytes: 5_000,
                cpu_percent: 2.0,
                exe_path: None,
            },
            ProcessInfo {
                pid: 3,
                name: "medium".to_string(),
                memory_bytes: 1_000,
                cpu_percent: 0.5,
                exe_path: None,
            },
        ];
        sort_processes_by_memory(&mut procs, 2);
        assert_eq!(procs.len(), 2);
        assert_eq!(procs[0].name, "large");
        assert_eq!(procs[1].name, "medium");
    }

    #[test]
    fn live_telemetry_and_process_probes_succeed_without_elevation() {
        let telemetry = collect_system_telemetry();
        assert!(!telemetry.os_name.is_empty());
        assert!(telemetry.logical_cores >= 1);
        assert!(telemetry.total_memory_bytes > 0);

        let top = collect_top_processes(5);
        assert!(!top.is_empty());
        assert!(top.len() <= 5);
        for pair in top.windows(2) {
            assert!(pair[0].memory_bytes >= pair[1].memory_bytes);
        }
    }
}
