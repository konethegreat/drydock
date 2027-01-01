//! Canonical JSON Schema generators for agent tool calls and IPC contracts.

use crate::action::{ActionPlan, PolicyDecision};
use crate::agent::GuardianVerdict;
use crate::diagnostics::DiagnosticReport;
use crate::scan::ScanSummary;
use schemars::{schema_for, JsonSchema};
use serde_json::Value;

/// Generates a JSON Schema value for any `JsonSchema`-implementing Drydock type.
pub fn json_schema_for<T: JsonSchema>() -> Value {
    serde_json::to_value(schema_for!(T)).unwrap_or(Value::Null)
}

/// JSON Schema describing an `ActionPlan` emitted by the Planner agent.
pub fn action_plan_schema() -> Value {
    json_schema_for::<ActionPlan>()
}

/// JSON Schema describing a `DiagnosticReport` produced by Scout probes.
pub fn diagnostic_report_schema() -> Value {
    json_schema_for::<DiagnosticReport>()
}

/// JSON Schema describing a bounded `ScanSummary` returned by the disk scanner.
pub fn scan_summary_schema() -> Value {
    json_schema_for::<ScanSummary>()
}

/// JSON Schema describing a `GuardianVerdict` returned by the independent reviewer.
pub fn guardian_verdict_schema() -> Value {
    json_schema_for::<GuardianVerdict>()
}

/// JSON Schema describing a `PolicyDecision` emitted by the deterministic Policy Gate.
pub fn policy_decision_schema() -> Value {
    json_schema_for::<PolicyDecision>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_has_required_fields(schema: &Value, expected_title: &str, fields: &[&str]) {
        assert_eq!(
            schema.get("title").and_then(Value::as_str),
            Some(expected_title)
        );
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .expect("schema must contain required array")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for field in fields {
            assert!(
                required.contains(field),
                "schema {expected_title} missing required field {field}"
            );
        }
    }

    #[test]
    fn generates_valid_action_plan_schema() {
        let s = action_plan_schema();
        assert_has_required_fields(&s, "ActionPlan", &["plan_id", "goal", "steps"]);
    }

    #[test]
    fn generates_valid_diagnostic_report_schema() {
        let s = diagnostic_report_schema();
        assert_has_required_fields(
            &s,
            "DiagnosticReport",
            &["collected_at", "telemetry", "top_processes", "bottlenecks"],
        );
    }

    #[test]
    fn generates_valid_scan_summary_schema() {
        let s = scan_summary_schema();
        assert_has_required_fields(
            &s,
            "ScanSummary",
            &["root_path", "total_bytes", "bloat_matches"],
        );
    }

    #[test]
    fn generates_valid_guardian_and_policy_schemas() {
        assert_has_required_fields(
            &guardian_verdict_schema(),
            "GuardianVerdict",
            &["approved", "summary", "blocked_step_ids"],
        );
        assert_has_required_fields(
            &policy_decision_schema(),
            "PolicyDecision",
            &[
                "allowed",
                "effective_tier",
                "plan_fingerprint",
                "violations",
            ],
        );
    }
}
