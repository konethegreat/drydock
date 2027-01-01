# drydock-agents

Multi-agent orchestration coordinating Scout, Planner, Guardian, Executor, and Verifier stages.

## Responsibilities

- **Scout:** Gathers compact read-only telemetry via `drydock-scanner` and `drydock-probes` drill-down tools.
- **Planner:** Translates a user goal and Scout summary into a typed `ActionPlan` with estimated impact, `RiskTier`, and rollback metadata.
- **Guardian:** Runs an independent review prompt with zero write access to critique the `ActionPlan` for safety risks, missing rollback steps, or goal mismatch. Returns structured approve/reject feedback with bounded retries.
- **Executor Bridge:** Hands approved plans through the deterministic Policy Gate in `drydock-actions` only after required user confirmation.
- **Verifier:** Runs post-action `drydock-probes` checks to confirm reclaimed space, applied settings, and healthy metrics; triggers automatic rollback on regression.

## Boundaries

- **Side effects:** Never mutates the OS directly; all execution flows through `drydock-actions`.
- **Prompt Injection Defense:** Treats all filesystem paths, metadata, and process strings as untrusted data fields in structured JSON responses.
- **Dependencies:** `drydock-core`, `drydock-scanner`, `drydock-probes`, `drydock-actions`, `drydock-byok`.

## Test Strategy (M3)

- Mock LLM contract tests verifying Scout aggregation limits, Guardian rejection loops, Policy Gate override when both Planner and Guardian approve an unsafe step, and Verifier-triggered automatic rollback.
