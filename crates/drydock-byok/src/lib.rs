//! BYOK OS keyring vault, path redactor, and multi-provider LLM client for Drydock.

pub mod adapters;
pub mod provider;
pub mod redactor;
pub mod router;
pub mod vault;

pub use adapters::{
    build_endpoint_url, build_request_body, map_http_status_error, parse_response_body,
    HttpLlmProvider, DEFAULT_TIMEOUT_SECS,
};
pub use provider::{ChatMessage, CompletionRequest, CompletionResponse, LlmProvider, ProviderKind};
pub use redactor::PathRedactor;
pub use router::{AgentModelRoute, ByokClient, ByokConfig};
pub use vault::{ApiKey, InMemoryVault, OsKeyringVault, SecretVault, KEYRING_SERVICE};
