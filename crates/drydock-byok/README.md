# drydock-byok

Bring-your-own-key (BYOK) credential vault integration and multi-provider LLM client adapter.

## Status

Implemented and verified (Milestone M3).

## Modules

- `vault.rs`: `ApiKey` wrapper (redacted `Debug` and `Display`), `SecretVault` trait, `OsKeyringVault` (target-scoped `keyring 3`: Windows Credential Manager, macOS Keychain, Linux Secret Service), and `InMemoryVault` for tests.
- `redactor.rs`: `PathRedactor` deterministically replacing local usernames and home paths with opaque tokens before outbound requests and restoring them on-device.
- `provider.rs`: `ProviderKind` (`OpenAi`, `Anthropic`, `Gemini`, `OpenRouter`, `Ollama`), `ChatMessage`, `CompletionRequest`, `CompletionResponse`, and `LlmProvider` trait.
- `adapters.rs`: Request builders, response parsers, HTTP error mapper (401/403/429/invalid JSON without key leaks), and `HttpLlmProvider` backed by `ureq 2`.
- `router.rs`: `AgentModelRoute`, `ByokConfig` with per-agent role overrides, and `ByokClient` uniting vault lookup, optional path redaction, and transport.

## Boundaries

- **Side effects:** Network calls only to user-configured endpoints; credentials read/written only through the OS keyring.
- **Verification:** `cargo test -p drydock-byok` (10 unit tests passing).
