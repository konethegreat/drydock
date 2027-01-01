//! Shared error definitions for Drydock crates.

use thiserror::Error;

/// Unified error type returned across Drydock core operations.
#[derive(Debug, Error)]
pub enum DrydockError {
    /// An input value or state transition violated a domain invariant.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// A requested state transition is not permitted from the current state.
    #[error("invalid state transition from {from} to {to}")]
    InvalidStateTransition { from: String, to: String },

    /// The deterministic Policy Gate blocked an action step or plan.
    #[error("policy denied: {0}")]
    PolicyDenied(String),

    /// A filesystem or OS I/O operation failed.
    #[error("io error at {path}: {message}")]
    Io { path: String, message: String },

    /// JSON serialization or deserialization failed.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// A required resource or identifier was not found.
    #[error("not found: {0}")]
    NotFound(String),

    /// An external provider or system backend call failed.
    #[error("backend error: {0}")]
    Backend(String),
}

/// Convenience result alias for Drydock operations.
pub type DrydockResult<T> = Result<T, DrydockError>;

#[cfg(test)]
mod tests {
    use super::DrydockError;

    #[test]
    fn formats_state_transition_error() {
        let err = DrydockError::InvalidStateTransition {
            from: "planned".to_string(),
            to: "verified".to_string(),
        };
        assert_eq!(
            err.to_string(),
            "invalid state transition from planned to verified"
        );
    }

    #[test]
    fn formats_policy_denied_error() {
        let err = DrydockError::PolicyDenied("protected path".to_string());
        assert_eq!(err.to_string(), "policy denied: protected path");
    }

    #[test]
    fn converts_serde_json_error() {
        let json_err = serde_json::from_str::<serde_json::Value>("not-json").unwrap_err();
        let err: DrydockError = json_err.into();
        assert!(err.to_string().starts_with("serialization error:"));
    }
}
