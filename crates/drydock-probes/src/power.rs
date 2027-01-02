//! Read-only parsers and probes for power plans, Game Mode, and startup entries.

use drydock_core::{GameModeStatus, PowerPlanInfo, StartupEntry};
use std::process::Command;

/// Parses `powercfg /list` stdout into typed `PowerPlanInfo` records.
pub fn parse_powercfg_list(output: &str) -> Vec<PowerPlanInfo> {
    let mut plans = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let Some(after_colon) = trimmed.split_once("GUID:").map(|(_, rest)| rest.trim()) else {
            continue;
        };
        let mut parts = after_colon.splitn(2, char::is_whitespace);
        let Some(guid) = parts.next().map(str::trim).filter(|g| !g.is_empty()) else {
            continue;
        };
        let rest = parts.next().unwrap_or("").trim();
        let is_active = rest.ends_with('*');
        let name = rest
            .trim_end_matches('*')
            .trim()
            .trim_start_matches('(')
            .trim_end_matches(')')
            .trim()
            .to_string();
        plans.push(PowerPlanInfo {
            guid: guid.to_ascii_lowercase(),
            name,
            is_active,
        });
    }
    plans
}

/// Parses `powercfg /getactivescheme` stdout and returns the active GUID.
pub fn parse_active_power_guid(output: &str) -> Option<String> {
    parse_powercfg_list(output)
        .into_iter()
        .next()
        .map(|p| p.guid)
}

/// Parses `reg query HKCU\Software\Microsoft\GameBar /v AutoGameModeEnabled` output.
pub fn parse_game_mode_reg(output: &str) -> GameModeStatus {
    for line in output.lines() {
        if !line.to_ascii_lowercase().contains("autogamemodeenabled") {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if let Some(last) = tokens.last() {
            return match *last {
                "0x1" | "1" => GameModeStatus::Enabled,
                "0x0" | "0" => GameModeStatus::Disabled,
                _ => GameModeStatus::Unknown,
            };
        }
    }
    GameModeStatus::Unknown
}

/// Parses `reg query <Run key>` output into read-only `StartupEntry` records.
pub fn parse_reg_run_entries(output: &str, source: &str) -> Vec<StartupEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("HKEY_") {
            continue;
        }
        let Some((name_part, rest)) = split_reg_value_line(trimmed) else {
            continue;
        };
        let command = rest.trim().to_string();
        let id = format!("{source}:{name_part}");
        entries.push(StartupEntry {
            id,
            name: name_part.to_string(),
            command,
            source: source.to_string(),
            enabled: true,
        });
    }
    entries
}

fn split_reg_value_line(line: &str) -> Option<(&str, &str)> {
    for ty in ["REG_SZ", "REG_EXPAND_SZ"] {
        if let Some((left, right)) = line.split_once(ty) {
            let name = left.trim();
            if !name.is_empty() {
                return Some((name, right));
            }
        }
    }
    None
}

/// Queries available Windows power plans via `powercfg /list` (empty on non-Windows).
pub fn collect_power_plans() -> Vec<PowerPlanInfo> {
    if !cfg!(windows) {
        return Vec::new();
    }
    match Command::new("powercfg").arg("/list").output() {
        Ok(out) if out.status.success() => {
            parse_powercfg_list(&String::from_utf8_lossy(&out.stdout))
        }
        _ => Vec::new(),
    }
}

/// Queries Windows Game Mode state via registry (returns `Unsupported` on non-Windows).
pub fn collect_game_mode_status() -> GameModeStatus {
    if !cfg!(windows) {
        return GameModeStatus::Unsupported;
    }
    match Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\GameBar",
            "/v",
            "AutoGameModeEnabled",
        ])
        .output()
    {
        Ok(out) if out.status.success() => {
            parse_game_mode_reg(&String::from_utf8_lossy(&out.stdout))
        }
        _ => GameModeStatus::Unknown,
    }
}

/// Enumerates read-only Run-key startup entries on Windows (empty on non-Windows).
pub fn collect_startup_entries() -> Vec<StartupEntry> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let keys = [
        (
            "hkcu_run",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            "hklm_run",
            r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run",
        ),
    ];
    let mut entries = Vec::new();
    for (source, key) in keys {
        if let Ok(out) = Command::new("reg").args(["query", key]).output() {
            if out.status.success() {
                entries.extend(parse_reg_run_entries(
                    &String::from_utf8_lossy(&out.stdout),
                    source,
                ));
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_powercfg_list_and_active_scheme() {
        let sample = "\
Existing Power Schemes (* Active)
-----------------------------------
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *
Power Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (High performance)
Power Scheme GUID: a1841308-3541-4fab-bc81-f71556f20b4a  (Power saver)
";
        let plans = parse_powercfg_list(sample);
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[0].name, "Balanced");
        assert!(plans[0].is_active);
        assert_eq!(plans[1].name, "High performance");
        assert!(!plans[1].is_active);

        let active = "Power Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (High performance)";
        assert_eq!(
            parse_active_power_guid(active).as_deref(),
            Some("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c")
        );
    }

    #[test]
    fn parses_game_mode_registry_values() {
        let enabled = "HKEY_CURRENT_USER\\Software\\Microsoft\\GameBar\n    AutoGameModeEnabled    REG_DWORD    0x1\n";
        let disabled = "    AutoGameModeEnabled    REG_DWORD    0x0\n";
        assert_eq!(parse_game_mode_reg(enabled), GameModeStatus::Enabled);
        assert_eq!(parse_game_mode_reg(disabled), GameModeStatus::Disabled);
        assert_eq!(
            parse_game_mode_reg("ERROR: not found"),
            GameModeStatus::Unknown
        );
    }

    #[test]
    fn parses_reg_run_startup_entries() {
        let sample = "\
HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run
    Steam    REG_SZ    \"C:\\Program Files (x86)\\Steam\\steam.exe\" -silent
    OneDrive    REG_EXPAND_SZ    \"%LOCALAPPDATA%\\OneDrive.exe\" /background
";
        let entries = parse_reg_run_entries(sample, "hkcu_run");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "hkcu_run:Steam");
        assert_eq!(entries[0].name, "Steam");
        assert!(entries[0].command.contains("steam.exe"));
        assert_eq!(entries[1].name, "OneDrive");
    }

    #[test]
    fn live_windows_probes_return_without_panicking() {
        let _plans = collect_power_plans();
        let _gm = collect_game_mode_status();
        let _startup = collect_startup_entries();
    }
}
