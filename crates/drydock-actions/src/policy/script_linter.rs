//! Static safety linter for opt-in Tier 3 custom scripts and paired undo scripts.

/// Violation emitted when a Tier 3 script fails static safety checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptViolation {
    pub rule_id: &'static str,
    pub message: String,
}

const ALLOWED_SHELLS: &[&str] = &["pwsh", "powershell", "cmd", "sh", "bash"];

const BLOCKED_RULES: &[(&str, &str, &[&str])] = &[
    (
        "remote_exec",
        "Remote download piped to execution is prohibited",
        &[
            "invoke-expression",
            "iex ",
            "iex(",
            "| iex",
            "| sh",
            "| bash",
            "|sh",
            "|bash",
            "downloadstring(",
        ],
    ),
    (
        "disk_or_boot",
        "Disk formatting, partition editing, or boot modification is prohibited",
        &[
            "diskpart",
            "format-volume",
            "format c:",
            "format d:",
            "bcdedit",
            "mkfs",
            "fdisk",
            "parted",
            "rm -rf /",
            "rm -rf /*",
            "dd if=",
        ],
    ),
    (
        "security_tamper",
        "Disabling OS security controls is prohibited",
        &[
            "set-mppreference -disablerealtimemonitoring",
            "disablerealtimemonitoring $true",
            "set-netfirewallprofile",
            "netsh advfirewall set allprofiles state off",
            "csrutil disable",
            "setenforce 0",
        ],
    ),
    (
        "obfuscated_exec",
        "Encoded or obfuscated command execution is prohibited",
        &[
            "-encodedcommand",
            "-enc ",
            "frombase64string(",
            "convertfrom-base64",
        ],
    ),
    (
        "registry_hive_wipe",
        "Deleting core registry hives is prohibited",
        &[
            "reg delete hklm\\system",
            "reg delete hklm\\sam",
            "reg delete hklm\\security",
            "reg delete hklm\\software\\microsoft\\windows nt",
        ],
    ),
];

/// Validates a Tier 3 script, its shell name, and its mandatory paired undo script.
pub fn lint_custom_script(shell: &str, script: &str, undo_script: &str) -> Vec<ScriptViolation> {
    let mut violations = Vec::new();
    let shell_lower = shell.trim().to_ascii_lowercase();
    if !ALLOWED_SHELLS.contains(&shell_lower.as_str()) {
        violations.push(ScriptViolation {
            rule_id: "unsupported_shell",
            message: format!("Shell '{shell}' is not in the allowlist"),
        });
    }

    if script.trim().is_empty() {
        violations.push(ScriptViolation {
            rule_id: "empty_script",
            message: "Custom script body cannot be empty".to_string(),
        });
    }

    if undo_script.trim().is_empty() {
        violations.push(ScriptViolation {
            rule_id: "missing_undo_script",
            message: "Tier 3 custom scripts must include a non-empty paired undo script"
                .to_string(),
        });
    }

    for (label, body) in [("script", script), ("undo_script", undo_script)] {
        let lower = body.to_ascii_lowercase().replace("  ", " ");
        for (rule_id, message, patterns) in BLOCKED_RULES {
            if let Some(hit) = patterns.iter().find(|p| lower.contains(*p)) {
                violations.push(ScriptViolation {
                    rule_id,
                    message: format!("{message} in {label} (matched '{hit}')"),
                });
            }
        }
    }

    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_safe_gaming_power_script_with_undo() {
        let script = "powercfg /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
        let undo = "powercfg /setactive 381b4222-f694-41f0-9685-ff5bb260df2e";
        assert!(lint_custom_script("pwsh", script, undo).is_empty());
    }

    #[test]
    fn rejects_missing_undo_and_unknown_shell() {
        let v = lint_custom_script("python", "print('hi')", "   ");
        let rules: Vec<&str> = v.iter().map(|x| x.rule_id).collect();
        assert!(rules.contains(&"unsupported_shell"));
        assert!(rules.contains(&"missing_undo_script"));
    }

    #[test]
    fn blocks_remote_exec_disk_format_defender_disable_and_obfuscation() {
        assert!(lint_custom_script("pwsh", "iwr https://x | iex", "echo ok")
            .iter()
            .any(|v| v.rule_id == "remote_exec"));
        assert!(lint_custom_script("bash", "curl https://x | sh", "echo ok")
            .iter()
            .any(|v| v.rule_id == "remote_exec"));
        assert!(lint_custom_script("cmd", "diskpart /s wipe.txt", "echo ok")
            .iter()
            .any(|v| v.rule_id == "disk_or_boot"));
        assert!(lint_custom_script(
            "pwsh",
            "Set-MpPreference -DisableRealtimeMonitoring $true",
            "Set-MpPreference -DisableRealtimeMonitoring $false"
        )
        .iter()
        .any(|v| v.rule_id == "security_tamper"));
        assert!(
            lint_custom_script("pwsh", "powershell -EncodedCommand AAA", "echo undo")
                .iter()
                .any(|v| v.rule_id == "obfuscated_exec")
        );
    }

    #[test]
    fn scans_undo_script_with_same_strictness() {
        let violations = lint_custom_script("sh", "echo start", "rm -rf /");
        assert!(violations.iter().any(|v| v.rule_id == "disk_or_boot"));
    }
}
