# drydock-byok

Bring-your-own-key (BYOK) credential vault integration and multi-provider LLM client adapter.

## Responsibilities

- Store and retrieve API keys exclusively in OS-native credential vaults (Windows Credential Manager, macOS Keychain, Linux Secret Service).
- Provide a unified async completion and structured tool-calling trait across OpenAI, Anthropic, Google Gemini, OpenRouter, and local Ollama.
- Support optional per-agent model routing (for example, a low-cost fast model for Scout/Guardian and a stronger reasoning model for Planner).
- Provide optional local path redaction that substitutes usernames and sensitive directory names before outbound requests leave the device.

## Boundaries

- **Side effects:** Network calls only to the user-configured LLM endpoint; credential reads/writes only through the OS keyring.
- **Security Invariant:** API keys are never persisted in SQLite, JSON config files, logs, error messages, or audit records.
- **Dependencies:** `drydock-core`, keyring crate, async HTTP client (`reqwest` or unified Rust LLM layer selected in M3).

## Test Strategy (M3)

- Mock HTTP adapter tests for each provider payload format and error handling (401, rate limits, timeouts, malformed JSON).
- Redaction tests confirming usernames and secret patterns never leak into outbound prompts or log lines.
