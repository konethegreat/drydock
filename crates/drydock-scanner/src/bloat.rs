//! Local bloat signature matching for caches, build outputs, and disk images.

use drydock_core::BloatCategory;
use std::path::Path;

/// Match criterion used by a bloat detection rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchPattern {
    /// Matches a directory whose final component equals this value (case-insensitive).
    DirName(&'static str),
    /// Matches when the normalized lowercase path contains this substring.
    PathContains(&'static str),
    /// Matches when the normalized lowercase path ends with this exact suffix.
    PathEndsWith(&'static str),
    /// Matches a file with this lowercase extension (without leading dot).
    FileExtension(&'static str),
}

/// Declarative rule describing one known storage consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BloatRule {
    pub id: &'static str,
    pub label: &'static str,
    pub category: BloatCategory,
    pub pattern: MatchPattern,
    pub safe_to_quarantine: bool,
    pub rationale: &'static str,
    pub is_dir: bool,
}

/// Collection of built-in bloat detection rules.
#[derive(Debug, Clone)]
pub struct BloatRegistry {
    rules: Vec<BloatRule>,
}

impl Default for BloatRegistry {
    fn default() -> Self {
        Self::with_default_rules()
    }
}

impl BloatRegistry {
    /// Returns the default registry covering shader caches, browsers, dev tools, OS temp, and VHDX.
    pub fn with_default_rules() -> Self {
        let rules = vec![
            BloatRule {
                id: "node_modules",
                label: "Node.js dependencies",
                category: BloatCategory::BuildArtifact,
                pattern: MatchPattern::DirName("node_modules"),
                safe_to_quarantine: true,
                rationale: "Reinstalled on demand with npm, pnpm, or yarn.",
                is_dir: true,
            },
            BloatRule {
                id: "cargo_target",
                label: "Cargo build output",
                category: BloatCategory::BuildArtifact,
                pattern: MatchPattern::DirName("target"),
                safe_to_quarantine: true,
                rationale: "Compiled Rust artifacts rebuilt by cargo.",
                is_dir: true,
            },
            BloatRule {
                id: "gradle_cache",
                label: "Gradle cache",
                category: BloatCategory::PackageManagerCache,
                pattern: MatchPattern::DirName(".gradle"),
                safe_to_quarantine: true,
                rationale: "Gradle downloads and caches dependencies automatically.",
                is_dir: true,
            },
            BloatRule {
                id: "pycache",
                label: "Python bytecode cache",
                category: BloatCategory::PythonEnvironment,
                pattern: MatchPattern::DirName("__pycache__"),
                safe_to_quarantine: true,
                rationale: "Python regenerates .pyc files on import.",
                is_dir: true,
            },
            BloatRule {
                id: "python_venv",
                label: "Python virtual environment",
                category: BloatCategory::PythonEnvironment,
                pattern: MatchPattern::DirName(".venv"),
                safe_to_quarantine: true,
                rationale: "Recreated from pyproject.toml or requirements.txt.",
                is_dir: true,
            },
            BloatRule {
                id: "nvidia_dxcache",
                label: "NVIDIA DirectX shader cache",
                category: BloatCategory::GpuShaderCache,
                pattern: MatchPattern::PathContains("/nvidia/dxcache"),
                safe_to_quarantine: true,
                rationale: "Driver recompiles shaders on game launch.",
                is_dir: true,
            },
            BloatRule {
                id: "nvidia_glcache",
                label: "NVIDIA OpenGL shader cache",
                category: BloatCategory::GpuShaderCache,
                pattern: MatchPattern::PathContains("/nvidia/glcache"),
                safe_to_quarantine: true,
                rationale: "Driver recompiles OpenGL shaders on launch.",
                is_dir: true,
            },
            BloatRule {
                id: "amd_dxcache",
                label: "AMD DirectX shader cache",
                category: BloatCategory::GpuShaderCache,
                pattern: MatchPattern::PathContains("/amd/dxcache"),
                safe_to_quarantine: true,
                rationale: "Driver recompiles shaders on game launch.",
                is_dir: true,
            },
            BloatRule {
                id: "directx_shader_cache",
                label: "Windows DirectX shader cache",
                category: BloatCategory::GpuShaderCache,
                pattern: MatchPattern::PathContains("/microsoft/directx/shader cache"),
                safe_to_quarantine: true,
                rationale: "Windows rebuilds DirectX shader cache as needed.",
                is_dir: true,
            },
            BloatRule {
                id: "chrome_cache",
                label: "Google Chrome cache",
                category: BloatCategory::BrowserCache,
                pattern: MatchPattern::PathContains("/google/chrome/user data/default/cache"),
                safe_to_quarantine: true,
                rationale: "Cached web assets re-fetched automatically.",
                is_dir: true,
            },
            BloatRule {
                id: "edge_cache",
                label: "Microsoft Edge cache",
                category: BloatCategory::BrowserCache,
                pattern: MatchPattern::PathContains("/microsoft/edge/user data/default/cache"),
                safe_to_quarantine: true,
                rationale: "Cached web assets re-fetched automatically.",
                is_dir: true,
            },
            BloatRule {
                id: "firefox_cache",
                label: "Firefox cache",
                category: BloatCategory::BrowserCache,
                pattern: MatchPattern::PathContains("/mozilla/firefox/profiles/"),
                safe_to_quarantine: false,
                rationale: "Profile folder may contain bookmarks; inspect cache2 only.",
                is_dir: true,
            },
            BloatRule {
                id: "windows_update_download",
                label: "Windows Update download cache",
                category: BloatCategory::OsTempOrUpdate,
                pattern: MatchPattern::PathContains("/softwaredistribution/download"),
                safe_to_quarantine: true,
                rationale: "Windows re-downloads pending update payloads if needed.",
                is_dir: true,
            },
            BloatRule {
                id: "user_temp",
                label: "User temporary directory",
                category: BloatCategory::OsTempOrUpdate,
                pattern: MatchPattern::PathEndsWith("/appdata/local/temp"),
                safe_to_quarantine: true,
                rationale: "Temporary staging directory; skip actively locked files.",
                is_dir: true,
            },
            BloatRule {
                id: "wsl_or_docker_vhdx",
                label: "WSL or Docker virtual disk image",
                category: BloatCategory::ContainerOrWslImage,
                pattern: MatchPattern::FileExtension("vhdx"),
                safe_to_quarantine: false,
                rationale: "Contains live Linux or container state. Compact instead of deleting.",
                is_dir: false,
            },
            BloatRule {
                id: "installer_exe",
                label: "Installer package (.msi)",
                category: BloatCategory::OrphanedInstaller,
                pattern: MatchPattern::FileExtension("msi"),
                safe_to_quarantine: false,
                rationale: "Review before quarantining in case repair or reinstall is needed.",
                is_dir: false,
            },
        ];
        Self { rules }
    }

    /// Returns all registered rules.
    pub fn rules(&self) -> &[BloatRule] {
        &self.rules
    }

    /// Evaluates `path` against registered rules and returns the first match.
    ///
    /// For `cargo_target`, requires a sibling `Cargo.toml` check when `parent_has_cargo_toml` is
    /// passed as `Some(false)` to avoid misclassifying unrelated folders named `target`.
    pub fn match_path(
        &self,
        path: &Path,
        is_dir: bool,
        parent_has_cargo_toml: Option<bool>,
    ) -> Option<&BloatRule> {
        let normalized = path
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        for rule in &self.rules {
            if rule.is_dir != is_dir {
                continue;
            }
            let matched = match &rule.pattern {
                MatchPattern::DirName(name) => {
                    if file_name != *name {
                        false
                    } else if rule.id == "cargo_target" {
                        parent_has_cargo_toml.unwrap_or_else(|| {
                            path.parent()
                                .map(|p| p.join("Cargo.toml").exists())
                                .unwrap_or(false)
                        })
                    } else {
                        true
                    }
                }
                MatchPattern::PathContains(needle) => normalized.contains(needle),
                MatchPattern::PathEndsWith(suffix) => {
                    normalized.trim_end_matches('/').ends_with(suffix)
                }
                MatchPattern::FileExtension(expected) => !ext.is_empty() && ext == *expected,
            };
            if matched {
                return Some(rule);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_known_build_and_shader_caches() {
        let reg = BloatRegistry::default();
        let nm = reg
            .match_path(Path::new("D:\\app\\node_modules"), true, None)
            .unwrap();
        assert_eq!(nm.id, "node_modules");
        assert!(nm.safe_to_quarantine);

        let cargo = reg
            .match_path(Path::new("D:\\rust\\proj\\target"), true, Some(true))
            .unwrap();
        assert_eq!(cargo.id, "cargo_target");

        let nv = reg
            .match_path(
                Path::new("C:\\Users\\alice\\AppData\\Local\\NVIDIA\\DXCache"),
                true,
                None,
            )
            .unwrap();
        assert_eq!(nv.category, BloatCategory::GpuShaderCache);
    }

    #[test]
    fn does_not_misclassify_plain_target_or_user_documents() {
        let reg = BloatRegistry::default();
        assert!(reg
            .match_path(Path::new("D:\\notes\\target"), true, Some(false))
            .is_none());
        assert!(reg
            .match_path(
                Path::new("C:\\Users\\alice\\Documents\\report.docx"),
                false,
                None
            )
            .is_none());
        assert!(reg
            .match_path(
                Path::new("C:\\Users\\alice\\Pictures\\photo.jpg"),
                false,
                None
            )
            .is_none());
    }

    #[test]
    fn marks_vhdx_and_msi_as_requiring_review_not_auto_quarantine() {
        let reg = BloatRegistry::default();
        let vhdx = reg
            .match_path(Path::new("C:\\wsl\\Ubuntu\\ext4.vhdx"), false, None)
            .unwrap();
        assert_eq!(vhdx.category, BloatCategory::ContainerOrWslImage);
        assert!(!vhdx.safe_to_quarantine);

        let msi = reg
            .match_path(
                Path::new("C:\\Users\\alice\\Downloads\\setup.msi"),
                false,
                None,
            )
            .unwrap();
        assert_eq!(msi.category, BloatCategory::OrphanedInstaller);
        assert!(!msi.safe_to_quarantine);
    }

    #[test]
    fn handles_mixed_case_and_forward_slashes() {
        let reg = BloatRegistry::default();
        let edge = reg
            .match_path(
                Path::new("C:/users/bob/appdata/local/Microsoft/Edge/User Data/Default/Cache"),
                true,
                None,
            )
            .unwrap();
        assert_eq!(edge.id, "edge_cache");
    }
}
