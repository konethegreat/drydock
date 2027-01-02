//! HTTP request builders, response parsers, and `ureq` transport for five LLM providers.

use crate::provider::{CompletionRequest, CompletionResponse, LlmProvider, ProviderKind};
use crate::vault::ApiKey;
use drydock_core::{DrydockError, DrydockResult};
use serde_json::{json, Value};
use std::time::Duration;

/// Default per-request HTTP timeout in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;

/// Builds the full endpoint URL for a completion request.
pub fn build_endpoint_url(req: &CompletionRequest) -> String {
    let base = req
        .base_url_override
        .as_deref()
        .unwrap_or_else(|| req.provider.default_base_url())
        .trim_end_matches('/');
    match req.provider {
        ProviderKind::OpenAi | ProviderKind::OpenRouter => format!("{base}/chat/completions"),
        ProviderKind::Anthropic => format!("{base}/messages"),
        ProviderKind::Gemini => format!("{base}/models/{}:generateContent", req.model),
        ProviderKind::Ollama => format!("{base}/chat"),
    }
}

/// Builds the provider-specific JSON request body.
pub fn build_request_body(req: &CompletionRequest) -> Value {
    match req.provider {
        ProviderKind::OpenAi | ProviderKind::OpenRouter => {
            let mut msgs = vec![json!({ "role": "system", "content": req.system_prompt })];
            for m in &req.messages {
                msgs.push(json!({ "role": m.role, "content": m.content }));
            }
            let mut body = json!({
                "model": req.model,
                "messages": msgs,
            });
            if req.json_mode {
                body["response_format"] = json!({ "type": "json_object" });
            }
            if let Some(temp) = req.temperature {
                body["temperature"] = json!(temp);
            }
            if let Some(max) = req.max_tokens {
                body["max_tokens"] = json!(max);
            }
            body
        }
        ProviderKind::Anthropic => {
            let msgs: Vec<Value> = req
                .messages
                .iter()
                .map(|m| json!({ "role": m.role, "content": m.content }))
                .collect();
            let mut body = json!({
                "model": req.model,
                "system": req.system_prompt,
                "messages": msgs,
                "max_tokens": req.max_tokens.unwrap_or(2048),
            });
            if let Some(temp) = req.temperature {
                body["temperature"] = json!(temp);
            }
            body
        }
        ProviderKind::Gemini => {
            let contents: Vec<Value> = req
                .messages
                .iter()
                .map(|m| {
                    let role = if m.role == "assistant" {
                        "model"
                    } else {
                        "user"
                    };
                    json!({ "role": role, "parts": [{ "text": m.content }] })
                })
                .collect();
            let mut gen_cfg = json!({});
            if req.json_mode {
                gen_cfg["responseMimeType"] = json!("application/json");
            }
            if let Some(temp) = req.temperature {
                gen_cfg["temperature"] = json!(temp);
            }
            if let Some(max) = req.max_tokens {
                gen_cfg["maxOutputTokens"] = json!(max);
            }
            json!({
                "systemInstruction": { "parts": [{ "text": req.system_prompt }] },
                "contents": contents,
                "generationConfig": gen_cfg,
            })
        }
        ProviderKind::Ollama => {
            let mut msgs = vec![json!({ "role": "system", "content": req.system_prompt })];
            for m in &req.messages {
                msgs.push(json!({ "role": m.role, "content": m.content }));
            }
            let mut body = json!({
                "model": req.model,
                "messages": msgs,
                "stream": false,
            });
            if req.json_mode {
                body["format"] = json!("json");
            }
            body
        }
    }
}

/// Parses a provider JSON response into a unified `CompletionResponse`.
pub fn parse_response_body(
    provider: ProviderKind,
    default_model: &str,
    body: &Value,
) -> DrydockResult<CompletionResponse> {
    match provider {
        ProviderKind::OpenAi | ProviderKind::OpenRouter => {
            let content = body
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    DrydockError::Backend(
                        "missing choices[0].message.content in response".to_string(),
                    )
                })?
                .to_string();
            let model = body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or(default_model)
                .to_string();
            Ok(CompletionResponse {
                content,
                model,
                prompt_tokens: body.pointer("/usage/prompt_tokens").and_then(Value::as_u64),
                completion_tokens: body
                    .pointer("/usage/completion_tokens")
                    .and_then(Value::as_u64),
            })
        }
        ProviderKind::Anthropic => {
            let content = body
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    DrydockError::Backend(
                        "missing content[0].text in Anthropic response".to_string(),
                    )
                })?
                .to_string();
            let model = body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or(default_model)
                .to_string();
            Ok(CompletionResponse {
                content,
                model,
                prompt_tokens: body.pointer("/usage/input_tokens").and_then(Value::as_u64),
                completion_tokens: body.pointer("/usage/output_tokens").and_then(Value::as_u64),
            })
        }
        ProviderKind::Gemini => {
            let content = body
                .pointer("/candidates/0/content/parts/0/text")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    DrydockError::Backend(
                        "missing candidates[0].content.parts[0].text in Gemini response"
                            .to_string(),
                    )
                })?
                .to_string();
            Ok(CompletionResponse {
                content,
                model: default_model.to_string(),
                prompt_tokens: body
                    .pointer("/usageMetadata/promptTokenCount")
                    .and_then(Value::as_u64),
                completion_tokens: body
                    .pointer("/usageMetadata/candidatesTokenCount")
                    .and_then(Value::as_u64),
            })
        }
        ProviderKind::Ollama => {
            let content = body
                .pointer("/message/content")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    DrydockError::Backend("missing message.content in Ollama response".to_string())
                })?
                .to_string();
            let model = body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or(default_model)
                .to_string();
            Ok(CompletionResponse {
                content,
                model,
                prompt_tokens: body.get("prompt_eval_count").and_then(Value::as_u64),
                completion_tokens: body.get("eval_count").and_then(Value::as_u64),
            })
        }
    }
}

/// Maps HTTP status errors into clear user-facing messages without echoing API keys.
pub fn map_http_status_error(provider: ProviderKind, status: u16) -> DrydockError {
    match status {
        401 | 403 => DrydockError::Backend(format!(
            "{provider} authentication failed (HTTP {status}): verify API key in OS keyring"
        )),
        429 => DrydockError::Backend(format!(
            "{provider} rate limit exceeded (HTTP 429): retry after a short pause"
        )),
        code => DrydockError::Backend(format!("{provider} returned HTTP {code}")),
    }
}

/// Blocking `ureq` HTTP provider implementation.
#[derive(Debug, Clone)]
pub struct HttpLlmProvider {
    agent: ureq::Agent,
}

impl Default for HttpLlmProvider {
    fn default() -> Self {
        Self::new(DEFAULT_TIMEOUT_SECS)
    }
}

impl HttpLlmProvider {
    /// Creates an HTTP provider with the specified per-request timeout.
    pub fn new(timeout_secs: u64) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(timeout_secs.max(1)))
            .build();
        Self { agent }
    }
}

impl LlmProvider for HttpLlmProvider {
    fn complete(
        &self,
        req: &CompletionRequest,
        api_key: Option<&ApiKey>,
    ) -> DrydockResult<CompletionResponse> {
        if req.provider.requires_api_key() && api_key.is_none() {
            return Err(DrydockError::InvalidInput(format!(
                "missing API key for provider {}",
                req.provider
            )));
        }

        let url = build_endpoint_url(req);
        let body = build_request_body(req);
        let mut request = self
            .agent
            .post(&url)
            .set("Content-Type", "application/json");

        if let Some(key) = api_key {
            let secret = key.expose_secret();
            request = match req.provider {
                ProviderKind::OpenAi | ProviderKind::OpenRouter => {
                    request.set("Authorization", &format!("Bearer {secret}"))
                }
                ProviderKind::Anthropic => request
                    .set("x-api-key", secret)
                    .set("anthropic-version", "2023-06-01"),
                ProviderKind::Gemini => request.set("x-goog-api-key", secret),
                ProviderKind::Ollama => request,
            };
        }

        let response = match request.send_json(body) {
            Ok(resp) => resp,
            Err(ureq::Error::Status(code, _)) => {
                return Err(map_http_status_error(req.provider, code))
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(DrydockError::Backend(format!(
                    "{} transport error: {}",
                    req.provider,
                    t.kind()
                )));
            }
        };

        let json_body: Value = response.into_json().map_err(|e| {
            DrydockError::Backend(format!("invalid JSON from {}: {e}", req.provider))
        })?;
        parse_response_body(req.provider, &req.model, &json_body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ChatMessage;

    fn sample_req(provider: ProviderKind) -> CompletionRequest {
        CompletionRequest {
            provider,
            model: "test-model".to_string(),
            system_prompt: "Be concise".to_string(),
            messages: vec![ChatMessage::user("hello")],
            json_mode: true,
            temperature: Some(0.1),
            max_tokens: Some(512),
            base_url_override: None,
        }
    }

    #[test]
    fn builds_endpoints_and_bodies_for_all_five_providers() {
        for p in [
            ProviderKind::OpenAi,
            ProviderKind::Anthropic,
            ProviderKind::Gemini,
            ProviderKind::OpenRouter,
            ProviderKind::Ollama,
        ] {
            let req = sample_req(p);
            let url = build_endpoint_url(&req);
            assert!(url.starts_with("http"));
            let body = build_request_body(&req);
            assert!(body.is_object());
        }
        assert!(build_endpoint_url(&sample_req(ProviderKind::Gemini))
            .contains("/models/test-model:generateContent"));
        assert!(build_request_body(&sample_req(ProviderKind::OpenAi))
            .pointer("/response_format/type")
            .is_some());
        assert_eq!(
            build_request_body(&sample_req(ProviderKind::Ollama)).get("stream"),
            Some(&json!(false))
        );
    }

    #[test]
    fn parses_responses_for_all_five_providers() {
        let openai = json!({
            "model": "gpt-test",
            "choices": [{ "message": { "content": "{\"ok\":true}" } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5 }
        });
        let r = parse_response_body(ProviderKind::OpenAi, "fallback", &openai).unwrap();
        assert_eq!(r.content, "{\"ok\":true}");
        assert_eq!(r.prompt_tokens, Some(10));

        let anthropic = json!({
            "model": "claude-test",
            "content": [{ "text": "hello" }],
            "usage": { "input_tokens": 7, "output_tokens": 3 }
        });
        assert_eq!(
            parse_response_body(ProviderKind::Anthropic, "fallback", &anthropic)
                .unwrap()
                .content,
            "hello"
        );

        let gemini = json!({
            "candidates": [{ "content": { "parts": [{ "text": "gem" }] } }],
            "usageMetadata": { "promptTokenCount": 4, "candidatesTokenCount": 2 }
        });
        assert_eq!(
            parse_response_body(ProviderKind::Gemini, "gemini-test", &gemini)
                .unwrap()
                .content,
            "gem"
        );

        let ollama = json!({
            "model": "llama3",
            "message": { "content": "local" },
            "prompt_eval_count": 12,
            "eval_count": 6
        });
        assert_eq!(
            parse_response_body(ProviderKind::Ollama, "llama3", &ollama)
                .unwrap()
                .content,
            "local"
        );
    }

    #[test]
    fn handles_malformed_payloads_and_http_errors_without_leaking_keys() {
        assert!(parse_response_body(ProviderKind::OpenAi, "m", &json!({})).is_err());
        let err401 = map_http_status_error(ProviderKind::Anthropic, 401);
        assert!(err401.to_string().contains("401"));
        let err429 = map_http_status_error(ProviderKind::OpenAi, 429);
        assert!(err429.to_string().contains("rate limit"));
    }
}
