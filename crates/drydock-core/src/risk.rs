//! Risk tier definitions and monotonic upgrade rules.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Safety tier assigned to every Drydock operation.
///
/// The ordering is strictly from lowest to highest risk so the Policy Gate
/// can upgrade (and never downgrade) a step's required approval tier.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RiskTier {
    /// Read-only inspection with zero side effects.
    Tier0ReadOnly = 0,
    /// Reversible cleanup or temporary session tuning.
    Tier1SafeReversible = 1,
    /// Elevated OS setting, startup, service, or compaction change.
    Tier2ElevatedSystem = 2,
    /// Opt-in custom script with static safety checks and paired undo script.
    Tier3GuardedScript = 3,
}

impl RiskTier {
    /// Returns the higher of `self` and `other`, ensuring tiers only escalate.
    pub fn upgrade_to(self, other: RiskTier) -> RiskTier {
        if other > self {
            other
        } else {
            self
        }
    }

    /// True when executing this tier requires a pre-action OS restore point if supported.
    pub fn requires_restore_point(self) -> bool {
        self >= RiskTier::Tier2ElevatedSystem
    }

    /// True when the UI must show an explicit per-item diff before execution.
    pub fn requires_explicit_diff(self) -> bool {
        self >= RiskTier::Tier2ElevatedSystem
    }

    /// True when the operation mutates files or OS configuration.
    pub fn is_mutating(self) -> bool {
        self >= RiskTier::Tier1SafeReversible
    }

    /// Numeric tier value (0 through 3).
    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

impl fmt::Display for RiskTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RiskTier::Tier0ReadOnly => write!(f, "tier_0_read_only"),
            RiskTier::Tier1SafeReversible => write!(f, "tier_1_safe_reversible"),
            RiskTier::Tier2ElevatedSystem => write!(f, "tier_2_elevated_system"),
            RiskTier::Tier3GuardedScript => write!(f, "tier_3_guarded_script"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RiskTier;

    #[test]
    fn ordering_is_strictly_ascending() {
        assert!(RiskTier::Tier0ReadOnly < RiskTier::Tier1SafeReversible);
        assert!(RiskTier::Tier1SafeReversible < RiskTier::Tier2ElevatedSystem);
        assert!(RiskTier::Tier2ElevatedSystem < RiskTier::Tier3GuardedScript);
    }

    #[test]
    fn upgrade_is_monotonic_and_never_downgrades() {
        assert_eq!(
            RiskTier::Tier1SafeReversible.upgrade_to(RiskTier::Tier2ElevatedSystem),
            RiskTier::Tier2ElevatedSystem
        );
        assert_eq!(
            RiskTier::Tier3GuardedScript.upgrade_to(RiskTier::Tier0ReadOnly),
            RiskTier::Tier3GuardedScript
        );
    }

    #[test]
    fn tier_requirements_match_safety_model() {
        assert!(!RiskTier::Tier0ReadOnly.is_mutating());
        assert!(RiskTier::Tier1SafeReversible.is_mutating());
        assert!(!RiskTier::Tier1SafeReversible.requires_restore_point());
        assert!(RiskTier::Tier2ElevatedSystem.requires_restore_point());
        assert!(RiskTier::Tier2ElevatedSystem.requires_explicit_diff());
        assert!(RiskTier::Tier3GuardedScript.requires_explicit_diff());
    }

    #[test]
    fn serde_round_trips_snake_case() {
        let json = serde_json::to_string(&RiskTier::Tier2ElevatedSystem).unwrap();
        assert_eq!(json, "\"tier2_elevated_system\"");
        let parsed: RiskTier = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, RiskTier::Tier2ElevatedSystem);
    }
}
