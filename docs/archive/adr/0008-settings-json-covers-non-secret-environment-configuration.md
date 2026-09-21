# ADR-0008: Settings JSON Covers Non-Secret Environment Configuration

- **Status:** Accepted
- **Date:** 2026-05-16
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0010](../prd/0010-settings-json-parity-for-environment-configuration.md); [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0006](0006-separate-openai-api-key-and-codex-oauth-transports.md); [`src/config/mod.rs`](../../src/config/mod.rs); [Runtime files and configuration](../../README.md#runtime-files-and-configuration)
- **Supersedes:** None

## Context

`magi-code` uses `~/.mc/settings.json` for durable user preferences and environment variables for process-scoped runtime overrides. [PRD-0010](../prd/0010-settings-json-parity-for-environment-configuration.md) defines the product scope for closing the durable settings parity gap. Today the durable settings schema is narrower than the environment-variable surface: `Settings` includes provider, model, and context budget fields, while runtime behavior may also be affected by environment variables and terminal conventions documented in the README.

That split creates a configuration gap. Users can make some non-secret runtime choices persistent through `settings.json`, but other non-secret choices may require shell profile edits or wrapper scripts. Future configuration additions could widen the gap unless the schema rule is explicit.

The decision must also preserve the security boundary from ADR-0006: credentials and credential-like identifiers must not be copied into `settings.json`. Provider API keys, OAuth access tokens, refresh tokens, account ids, and auth records belong in provider-keyed `~/.mc/auth.json`, CLI/env short-lived overrides, or import/login mechanisms designed for credentials.

One bootstrap exception remains: values needed before `settings.json` can be located, such as `MC_HOME`, cannot be configured inside the file whose path they determine.

## Decision Drivers

- Give users one durable, inspectable settings file for non-secret runtime configuration.
- Keep secrets and credential material out of `settings.json` examples, schema fields, diagnostics, and writes.
- Preserve predictable precedence for temporary overrides: CLI flags should beat environment variables, and environment variables should beat persisted settings.
- Keep configuration parsing typed and testable in `src/config/mod.rs` instead of relying on ad hoc environment reads scattered through the runtime.
- Avoid making bootstrap path selection circular by treating `MC_HOME` and similar pre-settings values as environment-only.
- Leave room for future non-secret runtime options without requiring a new decision for every field.

## Options Considered

### Option A: Expand `settings.json` to cover every non-secret env-configurable runtime option

- Pros: Gives durable parity with process environment configuration; makes user configuration easier to audit; keeps a clear security rule; centralizes config resolution and precedence tests.
- Cons: Requires schema maintenance whenever new non-secret environment options are added; documentation and tests must distinguish normal runtime options from bootstrap environment-only values.

### Option B: Keep `settings.json` limited to provider, model, and context budget

- Pros: Minimal schema and smallest implementation surface.
- Cons: Forces users to persist other non-secret preferences in shell profiles or wrappers; creates two inconsistent configuration classes; makes future env additions easy to forget in durable config.

### Option C: Mirror all environment variables, including credentials, into `settings.json`

- Pros: Maximum apparent parity and a single file for all configuration.
- Cons: Violates the auth separation from ADR-0006; increases the chance of writing or committing secrets; encourages storing API keys, OAuth tokens, refresh tokens, and account ids in a general settings file.

## Decision

Chosen: **Expand `settings.json` to cover every non-secret env-configurable runtime option**.

Rationale: Durable configuration should be available for every `magi-code` runtime behavior that is safe to persist. The schema rule is: if an environment variable configures a non-secret runtime option after `MC_HOME`/paths are resolved, `~/.mc/settings.json` should expose an equivalent typed field or nested field. Credentials and bootstrap variables are explicitly outside this parity rule.

Precedence for any option that exists in multiple sources must remain deterministic:

1. CLI flags and in-session commands for the active process or explicit persisted edits.
2. Environment variables for process-local overrides.
3. `~/.mc/settings.json` for durable non-secret preferences.
4. Runtime defaults.

Credential resolution remains separate. API keys, OAuth access tokens, refresh tokens, account ids, and provider-keyed auth records must stay in auth/env mechanisms and must not be written to `settings.json`. `MC_API_KEY`, `OPENAI_API_KEY`, Codex OAuth values, and auth-file records are credential inputs, not settings parity candidates.

`MC_HOME` remains environment-only because it selects the runtime root and therefore the location of `settings.json` itself.

## Consequences

- **Positive:** Users can persist non-secret runtime preferences without editing shell startup files or writing wrappers.
- **Positive:** New non-secret environment configuration has a clear implementation checklist: add a typed settings field, document precedence, and test resolution.
- **Positive:** Secret handling remains separated from general settings and can keep stricter file permissions and redaction behavior.
- **Negative:** The settings schema becomes broader and must be kept synchronized with non-secret environment options.
- **Negative:** Some environment variables remain intentionally unmatched, so documentation must explain credential and bootstrap exclusions to avoid false expectations.
- **Follow-on constraints:** Future environment-variable configuration must be classified as non-secret runtime, credential/secret, or bootstrap before implementation. Only the non-secret runtime class gets `settings.json` parity.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API app.
- **apps/web:** Not applicable; no web UI is involved.
- **packages/shared:** Not applicable as named; equivalent shared runtime contracts should keep typed config structs synchronized with non-secret environment options.
- **packages/utils:** Not applicable as named; equivalent helpers should centralize env/settings/default resolution and secret redaction rules where useful.
- **Migration/ops:** `~/.mc/settings.json` remains the durable non-secret settings file under the `MC_HOME` root. Existing settings files should continue to deserialize with defaults for newly added optional fields. No credentials are migrated into settings.

Expected source and documentation impact:

- `src/config/mod.rs`: expand `Settings` and effective config resolution for non-secret env-configurable runtime options; keep credential resolution in `Auth`, `ProviderCredential`, and provider-keyed `~/.mc/auth.json` paths.
- `README.md`: document each non-secret settings field, its matching environment variable when one exists, and the precedence order. Explicitly state that credentials and `MC_HOME` are excluded from settings parity.
- Tests: cover source precedence, defaulting for absent fields, settings parity for each non-secret environment option, and rejection/absence of credential fields in settings examples and writes.

## Verification

- **Automated:** Add config tests proving each non-secret environment-variable runtime option can also be set through `~/.mc/settings.json`, with CLI/env/settings/default precedence preserved.
- **Automated:** Add tests proving credential inputs such as `MC_API_KEY`, `OPENAI_API_KEY`, OAuth access tokens, refresh tokens, and account ids are not read from or written to `settings.json`.
- **Automated:** Add deserialization/default tests proving existing settings files without new optional fields continue to load.
- **Manual:** In an isolated `MC_HOME`, configure representative non-secret options through `settings.json`, override them with environment variables, and confirm effective runtime behavior follows the documented precedence without printing or storing secrets.

## Notes

Do not add placeholder secret fields to `settings.json`, even with redacted examples. Redacted examples are still schema suggestions and would make future secret leakage more likely. Keep auth examples in the auth documentation and ensure they use placeholders only.

If a future option is ambiguous, classify it conservatively as credential/secret until it is proven safe to persist in a general settings file. Durable convenience is not worth credential spillage. That is how you get a very fast incident report.

## Status History

- 2026-05-16: Accepted
