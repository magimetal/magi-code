# ADR-0058: Remove the Claude Code Subscription Provider

- **Status:** Accepted
- **Date:** 2026-08-23
- **Decision Maker:** Magi Metal
- **Related:** [CHANGELOG](../../CHANGELOG.md); [Provider authentication](../features/provider-authentication.md); [Troubleshooting](../features/troubleshooting.md); [PRD-0063](../prd/0063-built-in-view-image-tool.md); [PRD-0065](../prd/0065-prompt-guidance-eval-harness.md); [ADR-0043](0043-prompt-guidance-eval-harness-architecture.md); [ADR-0044](0044-view-image-tool-uses-tool-internal-vision-http-requests.md); [ADR-0063](0063-remove-prompt-guidance-eval-harness.md); [historical duplicate view-image ADR-0042](0042-view-image-tool-uses-tool-internal-vision-http-requests.md)
- **Supersedes:** Claude Code-specific scope in [ADR-0043](0043-prompt-guidance-eval-harness-architecture.md), [ADR-0044](0044-view-image-tool-uses-tool-internal-vision-http-requests.md), and the duplicate historical view-image record [ADR-0042](0042-view-image-tool-uses-tool-internal-vision-http-requests.md)

## Context

magi-code had two Anthropic routes: the first-class `anthropic` Messages provider using API keys, and a separate `claude-code` provider using Claude Code subscription/OAuth credentials. The second route required its own provider transport, credential discovery and refresh, model aliases/catalog entries, login readiness, eval adapter, and `view_image` request path.

That split made provider selection and billing semantics difficult to explain. It also created a credential-boundary risk: a Claude Code subscription credential is not an Anthropic API key and must not be silently reused for API-key traffic. Existing settings, sessions, and scripts can still contain the retired `claude-code` provider/model id.

## Decision Drivers

- Keep one first-class Anthropic Messages path with clear API-key billing and auth rules.
- Do not reuse subscription OAuth credentials for API requests or silently change model, billing, or entitlement semantics.
- Make stale persisted selections fail with actionable migration guidance instead of failing later at an unrelated network or auth boundary.
- Remove duplicate provider-specific maintenance, catalog, login, eval, and image-request surfaces.
- Keep the migration explicit, secret-free, and easy to verify.

## Options Considered

### Option A: Retain `claude-code` as a subscription provider

- **Pros:** Existing subscription users keep their previous route and model selections.
- **Cons:** Retains a separate OAuth/credential surface, provider-specific maintenance, billing ambiguity, and duplicated eval/catalog/image/login behavior.

### Option B: Silently map `claude-code/<model>` to `anthropic/<model>`

- **Pros:** Old selections appear to keep working without user action.
- **Cons:** A model alias is not a safe model migration; the mapping could change model availability, billing, permissions, or credentials without consent. It also hides stale configuration and encourages OAuth reuse.

### Option C: Remove the provider and tombstone its identifier

- **Pros:** Leaves one clear Anthropic transport, fails stale state early, and gives users an explicit safe migration.
- **Cons:** Claude Code subscription access is removed; users must select a model and configure API-key auth again, and old selections no longer run automatically.

## Decision

Chosen: **Remove the `claude-code` subscription provider entirely and retain first-class Anthropic Messages through API keys only.**

The active Anthropic provider is `anthropic`. It resolves `ANTHROPIC_API_KEY` first, then provider-keyed `anthropic` API-key auth in `auth.json`. OAuth and no-auth credentials are not valid for this provider; the configured key must be an Anthropic API key.

The `claude-code` provider id is a tombstone, not an active provider. Selection and validation may recognize the retired id only to reject stale `claude-code/<model>` values with migration guidance. The id must not appear as a usable provider in model catalogs, login choices, eval adapters, prompt-dump targets, or `view_image` routing. There is no silent provider or model mapping.

Remove the Claude Code-specific provider/auth implementation and its eval, `view_image`, model-catalog, and login paths. Preserve the historical ADR and PRD body text that records the former scope, but mark that scope as superseded by this ADR.

## Migration

Users with a stale `claude-code/<model>` selection must explicitly choose `anthropic/<model>` and configure an Anthropic API key through `ANTHROPIC_API_KEY` or provider-keyed `anthropic` API-key auth. No model or auth record is migrated automatically. Claude Code subscription/OAuth credentials are not migrated, refreshed, or reused.

## Consequences

- **Positive:** Anthropic Messages has one supported provider and one understandable credential boundary.
- **Positive:** Stale selections fail early with a deterministic path to API-key configuration rather than silently changing billing or model behavior.
- **Positive:** Provider-specific OAuth, alias/catalog, login, eval, and image-request code is removed.
- **Negative:** Claude Code subscription users lose that access path and must obtain/configure Anthropic API access.
- **Negative:** Existing settings, sessions, scripts, and eval matrices that name `claude-code` require explicit updates.
- **Follow-on constraints:** Do not add OAuth or subscription reuse to `anthropic`, and do not reintroduce `claude-code` through a catalog alias, compatibility fallback, or hidden provider mapping without a new ADR.

## Implementation Impact

- **Provider/auth:** Keep `anthropic` Messages API-key resolution and rejection of OAuth/no-auth credentials; remove Claude Code transport, credential discovery/refresh, and auth records from active flows.
- **Selection/catalog:** Tombstone the retired id for actionable stale-selection errors; do not publish Claude Code models or aliases in active catalogs.
- **Eval and tools:** Remove the Claude Code eval adapter and provider target, and remove Claude Code-specific `view_image` request/auth routing.
- **Login:** Keep Anthropic API-key guidance and remove Claude Code subscription/OAuth login and readiness choices.
- **Documentation/governance:** Link this ADR from the changelog, provider-authentication/troubleshooting guidance, PRD revision histories, and historical ADR lifecycle records.
- **Migration/ops:** Do not rewrite settings, sessions, auth files, or cached model selections. A stale retired selection fails with guidance; users perform the provider/model and credential change themselves.

## Verification

- **Automated (at 2026-08-23 acceptance):** Provider validation, model selection, catalog, login, eval, prompt-dump, and `view_image` tests proved `claude-code` was not an active route and that stale selections failed with `anthropic/<model>` and API-key guidance.
- **Automated:** Anthropic auth tests prove `ANTHROPIC_API_KEY` and provider-keyed API-key auth work while OAuth, no-auth, OpenAI keys, and Claude OAuth are rejected or unused.
- **Automated:** Static checks prove no active Claude Code provider, OAuth, alias/catalog, eval, login, or image-request path remains, while historical ADR/PRD text is retained and linked to this ADR.
- **Documentation:** Verify ADR/PRD indexes, status-history links, provider-authentication migration text, and troubleshooting guidance agree with the active runtime.
- **Manual:** With an isolated `MC_HOME`, select `anthropic/<model>` using an Anthropic API key, then try a stale `claude-code/<model>` selection and confirm it fails without contacting a provider or consuming OAuth credentials.
- **Repository:** Run `git diff --check`.

## Notes

This decision removes a provider boundary, not Anthropic Messages support. The first-class `anthropic` provider remains the supported route for Anthropic API usage. Historical ADRs retain their original Claude Code rationale so the record is not rewritten to imply that the retired scope never existed.

## Status History

- 2026-08-23: Accepted; removed the Claude Code subscription provider and its provider-specific eval, image, catalog, and login paths; retained Anthropic Messages as API-key-only with a tombstoned `claude-code` id and explicit migration guidance.
- 2026-08-30: [ADR-0063](0063-remove-prompt-guidance-eval-harness.md) later removed the complete prompt-guidance eval subsystem and dedicated root `--dump-prompt` mode; this ADR remains active for the Claude Code provider tombstone and API-key auth migration decision.
