//! CLI command handlers and zero-dependency argument parser for `drydock`.

use drydock_actions::{
    build_mode_plan, PolicyGate, QuarantineManager, RollbackJournal, DEFAULT_RETENTION_DAYS,
};
use drydock_core::{ActionPlan, DrydockError, DrydockResult, PerformanceModeKind};
use drydock_probes::DiagnosticCollector;
use drydock_scanner::{
    find_known_caches, get_storage_overview, scan_directory, BloatRegistry, ScanOptions,
};
use std::fs;
use std::path::{Path, PathBuf};

/// Usage text printed for `--help` and missing arguments.
pub const USAGE: &str = "\
drydock - AI-powered storage recovery, diagnostics, and reversible tuning

USAGE:
  drydock scan <path> [--top N] [--json]
  drydock bloat <path> [--safe-only] [--json]
  drydock diagnose [--top N] [--json]
  drydock mode preview <gaming|dev|battery> [--game <exe>] [--json]
  drydock check-policy <plan.json>
  drydock quarantine list [--dir <path>]
  drydock journal list [--db <path>]
  drydock --help
";

/// Parses and executes `args` (excluding argv[0]), returning formatted stdout text.
pub fn run_cli(args: &[String]) -> DrydockResult<String> {
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        return Ok(USAGE.to_string());
    }

    match args[0].as_str() {
        "scan" => cmd_scan(&args[1..]),
        "bloat" => cmd_bloat(&args[1..]),
        "diagnose" => cmd_diagnose(&args[1..]),
        "mode" => cmd_mode(&args[1..]),
        "check-policy" => cmd_check_policy(&args[1..]),
        "quarantine" => cmd_quarantine(&args[1..]),
        "journal" => cmd_journal(&args[1..]),
        other => Err(DrydockError::InvalidInput(format!(
            "unknown command '{other}'. Run 'drydock --help' for usage."
        ))),
    }
}

fn flag_present(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].as_str())
}

fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB)
    } else if bytes as f64 >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB)
    } else {
        format!("{bytes} B")
    }
}

fn cmd_scan(args: &[String]) -> DrydockResult<String> {
    let target = args.first().ok_or_else(|| {
        DrydockError::InvalidInput("scan requires a target directory path".to_string())
    })?;
    let top = flag_value(args, "--top")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(10);
    let as_json = flag_present(args, "--json");

    let output = scan_directory(
        Path::new(target),
        &ScanOptions::default(),
        &BloatRegistry::default(),
    )?;
    let overview = get_storage_overview(&output, top);
    if as_json {
        return Ok(serde_json::to_string_pretty(&overview)?);
    }

    let mut lines = vec![
        format!("Root: {}", overview.root_path),
        format!(
            "Scanned: {} files, {} dirs, {} total ({} ms)",
            overview.file_count,
            overview.dir_count,
            format_bytes(overview.total_bytes),
            overview.duration_ms
        ),
        format!(
            "Reclaimable (safe): {}",
            format_bytes(overview.reclaimable_bytes())
        ),
        "Top entries:".to_string(),
    ];
    for entry in &overview.top_directories {
        lines.push(format!(
            "  {:>10}  {}",
            format_bytes(entry.bytes),
            entry.path
        ));
    }
    Ok(lines.join("\n"))
}

fn cmd_bloat(args: &[String]) -> DrydockResult<String> {
    let target = args.first().ok_or_else(|| {
        DrydockError::InvalidInput("bloat requires a target directory path".to_string())
    })?;
    let safe_only = flag_present(args, "--safe-only");
    let as_json = flag_present(args, "--json");

    let output = scan_directory(
        Path::new(target),
        &ScanOptions::default(),
        &BloatRegistry::default(),
    )?;
    let matches = find_known_caches(&output, None, 0, safe_only, 50);
    if as_json {
        return Ok(serde_json::to_string_pretty(&matches)?);
    }
    if matches.is_empty() {
        return Ok("No known bloat matches found.".to_string());
    }
    let mut lines = vec![format!("Found {} bloat candidate(s):", matches.len())];
    for m in &matches {
        let tag = if m.safe_to_quarantine {
            "safe"
        } else {
            "review"
        };
        lines.push(format!(
            "  [{tag}] {:>10}  {}  ({})",
            format_bytes(m.bytes),
            m.path,
            m.label
        ));
    }
    Ok(lines.join("\n"))
}

fn cmd_diagnose(args: &[String]) -> DrydockResult<String> {
    let top = flag_value(args, "--top")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5);
    let as_json = flag_present(args, "--json");
    let report = DiagnosticCollector::new(top).collect();
    if as_json {
        return Ok(serde_json::to_string_pretty(&report)?);
    }
    let mut lines = vec![
        format!(
            "OS: {} {}",
            report.telemetry.os_name, report.telemetry.os_version
        ),
        format!(
            "Memory: {} / {} ({:.1}% used)",
            format_bytes(report.telemetry.used_memory_bytes),
            format_bytes(report.telemetry.total_memory_bytes),
            report.telemetry.memory_used_ratio() * 100.0
        ),
        format!("Game Mode: {:?}", report.game_mode),
        format!("Bottlenecks: {}", report.bottlenecks.len()),
    ];
    for b in &report.bottlenecks {
        lines.push(format!("  [{:?}] {} - {}", b.severity, b.title, b.detail));
    }
    Ok(lines.join("\n"))
}

fn cmd_mode(args: &[String]) -> DrydockResult<String> {
    if args.first().map(String::as_str) != Some("preview") {
        return Err(DrydockError::InvalidInput(
            "expected 'mode preview <gaming|dev|battery>'".to_string(),
        ));
    }
    let mode_name = args.get(1).ok_or_else(|| {
        DrydockError::InvalidInput("mode preview requires <gaming|dev|battery>".to_string())
    })?;
    let mode = match mode_name.as_str() {
        "gaming" => PerformanceModeKind::Gaming,
        "dev" => PerformanceModeKind::DevCleanup,
        "battery" => PerformanceModeKind::BatterySaver,
        other => {
            return Err(DrydockError::InvalidInput(format!(
                "unknown mode '{other}'. Expected gaming, dev, or battery."
            )));
        }
    };
    let game = flag_value(args, "--game");
    let plan = build_mode_plan(mode, game, &[]);
    if flag_present(args, "--json") {
        return Ok(serde_json::to_string_pretty(&plan)?);
    }
    let mut lines = vec![
        format!("Mode Preview: {} ({})", mode, plan.goal),
        format!("Summary: {}", plan.summary),
        format!("Steps: {}", plan.steps.len()),
    ];
    for step in &plan.steps {
        lines.push(format!(
            "  - [{}] {} (undo: {})",
            step.requested_tier, step.title, step.rollback_description
        ));
    }
    Ok(lines.join("\n"))
}

fn cmd_check_policy(args: &[String]) -> DrydockResult<String> {
    let plan_path = args.first().ok_or_else(|| {
        DrydockError::InvalidInput("check-policy requires a path to a plan JSON file".to_string())
    })?;
    let raw = fs::read_to_string(plan_path).map_err(|e| DrydockError::Io {
        path: plan_path.clone(),
        message: e.to_string(),
    })?;
    let plan: ActionPlan = serde_json::from_str(&raw)?;
    let decision = PolicyGate::default().evaluate_plan(&plan);
    serde_json::to_string_pretty(&decision).map_err(DrydockError::from)
}

fn cmd_quarantine(args: &[String]) -> DrydockResult<String> {
    if args.first().map(String::as_str) != Some("list") {
        return Err(DrydockError::InvalidInput(
            "expected 'quarantine list [--dir <path>]'".to_string(),
        ));
    }
    let q_dir = flag_value(args, "--dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".drydock-quarantine"));
    let mgr = QuarantineManager::new(q_dir, DEFAULT_RETENTION_DAYS);
    let items = mgr.list()?;
    if items.is_empty() {
        return Ok("Quarantine is empty.".to_string());
    }
    let mut lines = vec![format!("Quarantined items: {}", items.len())];
    for item in items {
        lines.push(format!(
            "  {}  {}  {}",
            item.quarantine_id,
            format_bytes(item.bytes),
            item.original_path
        ));
    }
    Ok(lines.join("\n"))
}

fn cmd_journal(args: &[String]) -> DrydockResult<String> {
    if args.first().map(String::as_str) != Some("list") {
        return Err(DrydockError::InvalidInput(
            "expected 'journal list [--db <path>]'".to_string(),
        ));
    }
    let db_path = flag_value(args, "--db")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("drydock-journal.db"));
    if !db_path.exists() {
        return Ok(format!(
            "No journal database found at {}",
            db_path.display()
        ));
    }
    let audit_path = db_path.with_file_name("drydock-audit.jsonl");
    let journal = RollbackJournal::open(&db_path, audit_path)?;
    let sessions = journal.list_sessions()?;
    if sessions.is_empty() {
        return Ok("No recorded sessions.".to_string());
    }
    let mut lines = vec![format!("Recorded sessions: {}", sessions.len())];
    for s in sessions {
        lines.push(format!("  {}  [{}]  {}", s.session_id, s.state, s.goal));
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use drydock_core::{ActionKind, ActionStep, RiskTier};
    use tempfile::tempdir;
    use uuid::Uuid;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn help_and_unknown_command_behave_clearly() {
        let help = run_cli(&args(&["--help"])).unwrap();
        assert!(help.contains("drydock scan"));
        assert!(run_cli(&args(&["nonexistent"])).is_err());
    }

    #[test]
    fn scan_and_bloat_commands_report_fixture_caches() {
        let dir = tempdir().unwrap();
        let nm = dir.path().join("web").join("node_modules");
        fs::create_dir_all(&nm).unwrap();
        fs::write(nm.join("a.js"), vec![0u8; 256]).unwrap();

        let scan_out = run_cli(&args(&["scan", &dir.path().to_string_lossy(), "--json"])).unwrap();
        assert!(scan_out.contains("node_modules"));

        let bloat_out = run_cli(&args(&[
            "bloat",
            &dir.path().to_string_lossy(),
            "--safe-only",
        ]))
        .unwrap();
        assert!(bloat_out.contains("[safe]"));
    }

    #[test]
    fn mode_preview_and_check_policy_work_end_to_end() {
        let preview = run_cli(&args(&["mode", "preview", "gaming", "--game", "cod.exe"])).unwrap();
        assert!(preview.contains("High Performance"));

        let dir = tempdir().unwrap();
        let unsafe_plan = ActionPlan {
            plan_id: Uuid::new_v4(),
            goal: "Unsafe".to_string(),
            summary: "Bad".to_string(),
            created_at: Utc::now(),
            steps: vec![ActionStep {
                id: "s1".to_string(),
                title: "Bad".to_string(),
                rationale: "Bad".to_string(),
                requested_tier: RiskTier::Tier1SafeReversible,
                action: ActionKind::QuarantinePath {
                    path: r"C:\Windows\System32".to_string(),
                },
                estimated_bytes_reclaimed: 0,
                rollback_description: "Restore".to_string(),
            }],
            watchdog_executable: None,
        };
        let plan_file = dir.path().join("bad-plan.json");
        fs::write(&plan_file, serde_json::to_string(&unsafe_plan).unwrap()).unwrap();

        let out = run_cli(&args(&["check-policy", &plan_file.to_string_lossy()])).unwrap();
        assert!(out.contains("\"allowed\": false"));
    }

    #[test]
    fn quarantine_and_journal_list_handle_empty_locations() {
        let dir = tempdir().unwrap();
        let q = run_cli(&args(&[
            "quarantine",
            "list",
            "--dir",
            &dir.path().join("q").to_string_lossy(),
        ]))
        .unwrap();
        assert!(q.contains("empty"));

        let j = run_cli(&args(&[
            "journal",
            "list",
            "--db",
            &dir.path().join("missing.db").to_string_lossy(),
        ]))
        .unwrap();
        assert!(j.contains("No journal database found"));
    }

    #[test]
    fn diagnose_returns_valid_json() {
        let out = run_cli(&args(&["diagnose", "--top", "3", "--json"])).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert!(parsed.get("telemetry").is_some());
    }
}
