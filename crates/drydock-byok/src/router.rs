//! Per-agent model routing and privacy-preserving `ByokClient`.

use crate::provider::{
    ChatMessage, CompletionRequest, CompletionResponse, LlmProvider, ProviderKind,
};
use crate::redactor::PathRedactor;
use crate::vault::SecretVault;
use drydock_core::{AgentRole, DrydockError, DrydockResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Provider and model pairing assigned to an agent role.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentModelRoute {
    pub provider: ProviderKind,
    pub model: String,
    pub base_url_override: Option<String>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
}

/// User-facing BYOK configuration (contains zero secret API keys).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ByokConfig {
    pub default_route: AgentModelRoute,
    pub role_overrides: HashMap<AgentRole, AgentModelRoute>,
    pub redact_paths: bool,
}

impl ByokConfig {
    /// Creates a config routing all agents to `default_route` with path redaction enabled.
    pub fn with_default(default_route: AgentModelRoute) -> Self {
        Self {
            default_route,
            role_overrides: HashMap::new(),
            redact_paths: true,
        }
    }

    /// Assigns a dedicated route to a specific agent role (for example, fast model for Guardian).
    pub fn set_role_route(&mut self, role: AgentRole, route: AgentModelRoute) {
        self.role_overrides.insert(role, route);
    }

    /// Resolves the effective route for `role`.
    pub fn route_for(&self, role: AgentRole) -> &AgentModelRoute {
        self.role_overrides
            .get(&role)
            .unwrap_or(&self.default_route)
    }
}

/// High-level client combining keyring lookup, optional path redaction, and LLM transport.
pub struct ByokClient<'a, V: SecretVault, P: LlmProvider> {
    config: ByokConfig,
    vault: &'a V,
    provider: &'a P,
    redactor: PathRedactor,
}

impl<'a, V: SecretVault, P: LlmProvider> ByokClient<'a, V, P> {
    /// Creates a new `ByokClient`.
    pub fn new(config: ByokConfig, vault: &'a V, provider: &'a P, redactor: PathRedactor) -> Self {
        Self {
            config,
            vault,
            provider,
            redactor,
        }
    }

    /// Resolves the config route for `role`, loads its API key from `vault`, redacts paths if
    /// enabled, invokes `provider`, and restores redacted tokens on the response.
    pub fn complete_for_role(
        &self,
        role: AgentRole,
        system_prompt: &str,
        messages: Vec<ChatMessage>,
        json_mode: bool,
    ) -> DrydockResult<CompletionResponse> {
        let route = self.config.route_for(role);
        let api_key = self.vault.get_key(route.provider.keyring_account())?;
        if route.provider.requires_api_key() && api_key.is_none() {
            return Err(DrydockError::NotFound(format!(
                "no API key stored in OS keyring for provider {}",
                route.provider
            )));
        }

        let (scrubbed_system, scrubbed_messages) = if self.config.redact_paths {
            let sys = self.redactor.redact(system_prompt);
            let msgs = messages
                .into_iter()
                .map(|m| ChatMessage {
                    role: m.role,
                    content: self.redactor.redact(&m.content),
                })
                .collect();
            (sys, msgs)
        } else {
            (system_prompt.to_string(), messages)
        };

        let request = CompletionRequest {
            provider: route.provider,
            model: route.model.clone(),
            system_prompt: scrubbed_system,
            messages: scrubbed_messages,
            json_mode,
            temperature: route.temperature,
            max_tokens: route.max_tokens,
            base_url_override: route.base_url_override.clone(),
        };

        let mut response = self.provider.complete(&request, api_key.as_ref())?;
        if self.config.redact_paths {
            response.content = self.redactor.restore(&response.content);
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{ApiKey, InMemoryVault};
    use std::sync::Mutex;

    struct RecordingProvider {
        seen_requests: Mutex<Vec<CompletionRequest>>,
        reply: String,
    }

    impl LlmProvider for RecordingProvider {
        fn complete(
            &self,
            request: &CompletionRequest,
            _api_key: Option<&ApiKey>,
        ) -> DrydockResult<CompletionResponse> {
            self.seen_requests.lock().unwrap().push(request.clone());
            Ok(CompletionResponse {
                content: self.reply.clone(),
                model: request.model.clone(),
                prompt_tokens: Some(1),
                completion_tokens: Some(1),
            })
        }
    }

    #[test]
    fn routes_per_agent_and_redacts_and_restores_paths() {
        let mut cfg = ByokConfig::with_default(AgentModelRoute {
            provider: ProviderKind::OpenAi,
            model: "planner-model".to_string(),
            base_url_override: None,
            temperature: Some(0.1),
            max_tokens: Some(1024),
        });
        cfg.set_role_route(
            AgentRole::Guardian,
            AgentModelRoute {
                provider: ProviderKind::Ollama,
                model: "local-guard".to_string(),
                base_url_override: None,
                temperature: Some(0.0),
                max_tokens: Some(512),
            },
        );

        let vault = InMemoryVault::default();
        vault
            .set_key("openai", &ApiKey::new("sk-test-12345").unwrap())
            .unwrap();
        let provider = RecordingProvider {
            seen_requests: Mutex::new(Vec::new()),
            reply: "Inspect <USER_HOME>\\cache".to_string(),
        };
        let redactor = PathRedactor::new(vec![(
            r"C:\Users\Alice".to_string(),
            "<USER_HOME>".to_string(),
        )]);
        let client = ByokClient::new(cfg, &vault, &provider, redactor);

        let planner_resp = client
            .complete_for_role(
                AgentRole::Planner,
                "sys",
                vec![ChatMessage::user(r"Scan C:\Users\Alice\cache")],
                true,
            )
            .unwrap();
        assert_eq!(planner_resp.model, "planner-model");
        assert_eq!(planner_resp.content, r"Inspect C:\Users\Alice\cache");

        // Ollama override works without requiring a stored API key.
        let guardian_resp = client
            .complete_for_role(
                AgentRole::Guardian,
                "review",
                vec![ChatMessage::user("check")],
                true,
            )
            .unwrap();
        assert_eq!(guardian_resp.model, "local-guard");

        let recorded = provider.seen_requests.lock().unwrap();
        assert!(!recorded[0].messages[0].content.contains("Alice"));
        assert!(recorded[0].messages[0].content.contains("<USER_HOME>"));
    }

    #[test]
    fn fails_clearly_when_required_api_key_is_missing() {
        let cfg = ByokConfig::with_default(AgentModelRoute {
            provider: ProviderKind::Anthropic,
            model: "claude-test".to_string(),
            base_url_override: None,
            temperature: None,
            max_tokens: None,
        });
        let vault = InMemoryVault::default();
        let provider = RecordingProvider {
            seen_requests: Mutex::new(Vec::new()),
            reply: "never".to_string(),
        };
        let client = ByokClient::new(cfg, &vault, &provider, PathRedactor::default());
        assert!(client
            .complete_for_role(AgentRole::Planner, "s", vec![ChatMessage::user("u")], false)
            .is_err());
    }
}
