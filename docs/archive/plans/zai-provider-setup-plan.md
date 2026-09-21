# Z.ai Provider Setup / Implementation Plan

## Status update — 2026-06-14 live verification

- Live environment now has `ZAI_API_KEY` present in process env; secret was not printed or persisted.
- Z.ai `/models` returned HTTP 200 with OpenAI-style `data[]` shape; live sample returned 7 model ids (`glm-4.5`, `glm-4.5-air`, `glm-4.6`, `glm-4.7`, `glm-5`, `glm-5-turbo`, `glm-5.1`).
- Direct streamed Chat Completions request to `glm-5.2` returned HTTP 200, text `ok`, `[DONE]`, and usage metadata.
- `magi-code --provider zai --model glm-5.2 --print "Reply with exactly: ok"` exited 0 and returned `ok` with no secret leak in stdout/stderr.
- Isolated `MC_HOME` tool-loop smoke through `cargo run --bin magi-code` exited 0, used the `read` tool on `Cargo.toml`, persisted session JSONL with tool call and tool result evidence, and found no secret leak in stdout/stderr/session files.
- No Rust code changes were needed; existing OpenAI-compatible Chat Completions custom provider path works end-to-end for Z.ai simple chat and tool loop.

## Status update — 2026-06-14

- Configured user `~/.mc/settings.json` with custom provider `zai`, API root `https://api.z.ai/api/coding/paas/v4`, env var name `ZAI_API_KEY`, selected model `glm-5.2`, and 1M context budget.
- Credential-free provider/parser checks pass.
- Live Z.ai verification is blocked in this execution environment because `ZAI_API_KEY` is missing from process env; no secret was printed or persisted.

## Objective

Configure Z.ai GLM Coding Plan as an OpenAI-compatible custom provider in magi-code, prove a simple live request works with `ZAI_API_KEY`, then prove an agent/tool loop works. Add code only if Z.ai’s Chat Completions behavior exposes incompatibility.

## Evidence Snapshot

- **Observed:** Z.ai Tool Integration docs (`https://docs.z.ai/devpack/tool/others`, fetched 2026-06-14) say GLM Coding Plan OpenAI Chat Completions endpoint is `https://api.z.ai/api/coding/paas/v4`; Anthropic Messages endpoint is `https://api.z.ai/api/anthropic`.
- **Observed:** Z.ai model-switching docs (`https://docs.z.ai/devpack/latest-model`, fetched 2026-06-14) say choose OpenAI Compatible, base URL `https://api.z.ai/api/coding/paas/v4`, API key from Z.ai, model `glm-5.2`, support images off, context window `1000000` for `glm-5.2`.
- **Observed:** Z.ai API intro (`https://docs.z.ai/api-reference/introduction`, fetched 2026-06-14) says Bearer auth: `Authorization: Bearer ZAI_API_KEY`, Chat Completions endpoint appends `/chat/completions` to API root.
- **Observed:** magi-code custom providers append `/chat/completions`, `/responses`, and `/models` to `custom_providers.<id>.base_url` in `src/providers/openai/compatible.rs`; `src/config/custom_provider_config.rs` rejects endpoint URLs as `base_url`.
- **Observed:** magi-code default custom-provider mode is Chat Completions unless `use_responses_endpoint: true`; Z.ai docs require Chat Completions for OpenAI-compatible Coding Plan.
- **Observed:** `src/providers/stream.rs` parses OpenAI Chat Completions text deltas, tool-call deltas, usage, `[DONE]`, and `reasoning_content` as provider reasoning summaries.
- **Observed:** Live probe could not run in this planning harness because `ZAI_API_KEY` was not present in process env; no secret was printed.
- **Inferred:** Existing custom OpenAI-compatible provider should be sufficient for basic Z.ai runtime setup: no first-class provider is required unless live smoke exposes model catalog, stream, tool-call, or reasoning-preservation incompatibility.
- **Unknown:** Whether Z.ai `/models` on the Coding Plan endpoint returns OpenAI-compatible `{"data":[{"id":...}]}`. If not, direct `--provider zai --model glm-5.2` can still work, but `/model` discovery/selection may need fallback work.
- **Unknown:** Whether Z.ai requires chat `reasoning_content` to be preserved across tool-call continuations. Docs recommend preserved thinking for coding/tool scenarios; magi-code currently displays Chat Completions `reasoning_content` but does not echo it back in chat messages.

## Scope Boundaries

### In Scope

- Configure `custom_providers.zai` with OpenAI Chat Completions endpoint root.
- Select `zai/glm-5.2` and optional 1M context budget metadata.
- Live smoke with `ZAI_API_KEY` using redacted commands.
- Credential-free tests for existing custom-provider request construction and parser behavior.
- Conditional focused code fixes only if live smoke proves existing custom-provider support is insufficient.

### Out of Scope

- First-class native Z.ai provider unless OpenAI-compatible route fails.
- Anthropic Messages Z.ai endpoint support; magi-code custom provider path is OpenAI-compatible only.
- Storing Z.ai API key in `settings.json`, `auth.json`, logs, tests, sessions, or plan docs.
- Endpoint auto-detection.
- Broad provider refactor.

## Implementation Tasks

### 1. Configure Z.ai as existing custom provider

- **What:** Add non-secret Z.ai provider metadata and selected model.
- **Where:** User config `~/.mc/settings.json` or isolated `$MC_HOME/settings.json`; fields `custom_providers.zai`, `selected_model`, optional `context`.
- **Why:** magi-code already supports OpenAI-compatible custom providers; correct root URL/env var should route runtime requests to Z.ai without Rust changes.
- **Config target:**

```json
{
  "custom_providers": {
    "zai": {
      "label": "Z.ai",
      "base_url": "https://api.z.ai/api/coding/paas/v4",
      "api_key_env_var": "ZAI_API_KEY"
    }
  },
  "selected_model": {
    "provider": "zai",
    "model": "glm-5.2",
    "thinking_level": "default"
  },
  "context": {
    "enabled": true,
    "max_tokens": 1000000,
    "reserve_tokens": 16384,
    "keep_recent_tokens": 20000
  }
}
```

- **Acceptance criteria:**
  - `custom_providers.zai.base_url` is API root, not `/chat/completions`, `/models`, or `/responses`.
  - `api_key_env_var` stores only `ZAI_API_KEY`, not the secret value.
  - `use_responses_endpoint` is absent or `false`.
  - Active provider/model resolves to `zai` / `glm-5.2`.
- **Guardrails:**
  - Do not set `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` for Z.ai custom provider unless `api_key_env_var` explicitly names that variable. Use `ZAI_API_KEY` only.
  - Do not store real API key in repo or `settings.json`.
  - Do not use Z.ai Anthropic endpoint through magi-code custom provider.
- **Verification:**
  - `ZAI_API_KEY` present check without printing value: `test -n "${ZAI_API_KEY:-}" && echo ZAI_API_KEY_SET || echo ZAI_API_KEY_MISSING`
  - Config readiness: `magi-code --provider zai --model glm-5.2 --print "Reply with exactly: ok"`

### 2. Credential-free implementation verification before live testing

- **What:** Verify existing custom-provider construction, config validation, and stream parser tests.
- **Where:** `src/config/custom_provider_config.rs`, `src/config/mod.rs`, `src/providers/openai/compatible.rs`, `src/providers/openai/bodies.rs`, `src/providers/stream.rs`, `src/model_catalog.rs`.
- **Why:** Confirms no existing regression blocks Z.ai before spending live requests.
- **Acceptance criteria:**
  - Custom provider URL construction still appends `/chat/completions` and `/models` correctly.
  - Auth header uses `Bearer <runtime key>` and tests redact secret values.
  - Chat Completions parser handles text, tool calls, usage, `[DONE]`, and `reasoning_content` summary events.
- **Guardrails:**
  - Do not add network-dependent default tests.
  - Do not add real Z.ai credential fixtures.
- **Verification:**
  - `cargo test custom_provider`
  - `cargo test request_construction_selects_custom_chat_or_responses_endpoint_mode`
  - `cargo test chat_completion_reasoning_content_emits_reasoning_summary`
  - `cargo test stream_parser`
  - `cargo fmt --check`
  - `cargo check`

### 3. Live Z.ai catalog and simple chat smoke

- **What:** Run redacted live probes using `ZAI_API_KEY` from process env.
- **Where:** Z.ai endpoint `https://api.z.ai/api/coding/paas/v4`; magi-code CLI from repo root.
- **Why:** Proves real endpoint, auth, model id, and streaming response shape match current provider implementation.
- **Acceptance criteria:**
  - `/models` returns HTTP 200 and parseable OpenAI-style `data[].id`, or failure is recorded as catalog-only blocker.
  - Direct `POST /chat/completions` with `model=glm-5.2`, `stream=true`, `stream_options.include_usage=true` returns text `ok` and terminal completion.
  - `magi-code --provider zai --model glm-5.2 --print "Reply with exactly: ok"` exits 0 and prints `ok` without leaking API key.
- **Guardrails:**
  - Never echo `$ZAI_API_KEY`.
  - Do not pass `ZAI_API_KEY` to child process argv; live HTTP probes must use Python `urllib.request`/`http.client` with the `Authorization` header set inside Python process memory.
  - Pipe output through parser/sanitizer; print status, model ids, and response text only.
  - Keep prompt tiny to limit token spend.
- **Verification:**

```sh
python3 - <<'PY'
import json, os, sys, urllib.error, urllib.request
key = os.environ.get('ZAI_API_KEY')
if not key:
    print('ZAI_API_KEY_MISSING')
    sys.exit(1)
base = 'https://api.z.ai/api/coding/paas/v4'
headers = {'Authorization': 'Bearer ' + key}

def request_json(method, url, payload=None, accept='application/json'):
    body = None if payload is None else json.dumps(payload).encode()
    req_headers = dict(headers)
    req_headers['Accept'] = accept
    if payload is not None:
        req_headers['Content-Type'] = 'application/json'
    req = urllib.request.Request(url, data=body, headers=req_headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=45) as resp:
            return resp.status, resp.read().decode('utf-8', 'replace')
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read().decode('utf-8', 'replace')

status, body = request_json('GET', base + '/models')
print('MODELS_HTTP_STATUS', status)
try:
    data = json.loads(body)
    ids = [item.get('id') for item in data.get('data', []) if isinstance(item, dict) and item.get('id')]
    print('MODELS_COUNT', len(ids))
    print('MODELS_SAMPLE', ','.join(ids[:8]))
except Exception as exc:
    print('MODELS_PARSE_ERROR', type(exc).__name__)

payload = {
    'model': 'glm-5.2',
    'stream': True,
    'stream_options': {'include_usage': True},
    'messages': [{'role':'user','content':'Reply with exactly: ok'}],
}
status, stream = request_json('POST', base + '/chat/completions', payload, 'text/event-stream')
print('CHAT_HTTP_STATUS', status)
text = ''
usage_seen = False
for raw in stream.splitlines():
    raw = raw.strip()
    if not raw.startswith('data:'):
        continue
    data = raw[5:].strip()
    if data == '[DONE]':
        print('CHAT_DONE_SEEN yes')
        continue
    event = json.loads(data)
    for choice in event.get('choices') or []:
        text += ((choice.get('delta') or {}).get('content') or '')
    usage_seen = usage_seen or bool(event.get('usage'))
print('CHAT_TEXT', text[:80])
print('CHAT_USAGE_SEEN', 'yes' if usage_seen else 'no')
PY
```

```sh
magi-code --provider zai --model glm-5.2 --print "Reply with exactly: ok"
```

### 4. Live magi-code tool-loop smoke

- **What:** Force one local tool call through Z.ai via magi-code.
- **Where:** `src/providers/stream.rs` parser output, `src/providers/openai/bodies.rs` follow-up Chat Completions body, `src/agent/runner.rs` provider construction.
- **Why:** Coding-agent usefulness depends on tool-call continuation, not just one text response. Z.ai docs call out thinking/tool scenarios where reasoning content preservation may matter.
- **Acceptance criteria:**
  - Prompt causes one safe read/search/shell tool call and then final answer.
  - Isolated `$MC_HOME` session JSONL contains at least one tool-call event and one tool-result event from the smoke run.
  - Z.ai receives follow-up request after tool result without 400/422 reasoning/tool-call ordering error.
  - No API key appears in stdout, stderr, sessions, or diagnostics.
- **Guardrails:**
  - Use harmless prompt and bounded repo-local files.
  - Do not let live smoke modify files.
  - Do not add first-class provider code before this fails with evidence.
- **Verification:**

```sh
export MC_HOME="$(mktemp -d)"
# Add Task 1 settings to "$MC_HOME/settings.json" before running.
cargo run --bin magi-code -- --provider zai --model glm-5.2 --print "Use read tool on Cargo.toml, then reply with package name only."
python3 - <<'PY'
import json, os, pathlib
home = pathlib.Path(os.environ['MC_HOME'])
secret = os.environ.get('ZAI_API_KEY', '')
tool_call = False
tool_result = False
secret_leak = False
for path in home.rglob('*'):
    if not path.is_file():
        continue
    data = path.read_text(errors='ignore')
    if secret and secret in data:
        secret_leak = True
    for line in data.splitlines():
        try:
            event = json.loads(line)
        except Exception:
            continue
        text = json.dumps(event)
        tool_call = tool_call or 'tool' in text.lower() and 'call' in text.lower()
        tool_result = tool_result or 'tool' in text.lower() and 'result' in text.lower()
print('TOOL_CALL_SEEN', 'yes' if tool_call else 'no')
print('TOOL_RESULT_SEEN', 'yes' if tool_result else 'no')
print('SECRET_LEAK_FOUND' if secret_leak else 'NO_SECRET_LEAK_FOUND')
PY
```

### 5. Conditional fix: Z.ai `/models` incompatibility

- **What:** If `/models` is missing/non-OpenAI but chat works, add narrow catalog fallback or docs path.
- **Where:** `src/model_catalog.rs`, `src/providers/openai/catalog.rs`, `docs/features/provider-authentication.md`, `README.md` if user-visible behavior changes.
- **Why:** Runtime can work with explicit `--provider/--model`, but `/model zai/glm-5.2` and catalog UI need reliable model metadata.
- **Acceptance criteria:**
  - If Z.ai `/models` works, no code change.
  - If Z.ai `/models` fails but chat works, user still has documented direct CLI/settings path.
  - If code fallback is added, it is provider-id-scoped to configured `zai` only and returns at least `zai/glm-5.2` with `context_window=1000000`, without affecting other custom providers.
- **Guardrails:**
  - Do not hardcode secrets.
  - Do not change generic custom provider catalog behavior for all providers unless test proves generic bug.
  - Do not infer Z.ai from host if provider id is not `zai`.
- **Verification:**
  - `cargo test model_catalog`
  - `cargo test custom_provider`
  - Manual: `/model zai/glm-5.2` or equivalent model selection succeeds.

### 6. Conditional fix: Z.ai chat `reasoning_content` continuation incompatibility

- **What:** If live tool-loop fails because Z.ai requires preserved `reasoning_content`, preserve Chat Completions reasoning content in replayed assistant tool-call messages.
- **Where:** `src/providers/stream.rs` to retain accumulated chat `reasoning_content` with synthesized assistant tool-call response item; `src/providers/openai/bodies.rs` to pass `reasoning_content` through sanitized assistant chat messages; focused tests in `src/providers/stream.rs` and `src/providers/openai/tests.rs`.
- **Why:** Z.ai coding endpoint can emit reasoning content during tool use; follow-up requests may need same field to maintain/recover conversation state.
- **Acceptance criteria:**
  - Chat stream with `choices[0].delta.reasoning_content` before tool-call deltas emits normal reasoning summary events and stores replay-safe `reasoning_content` on assistant tool-call response item.
  - Follow-up Chat Completions body includes `reasoning_content` only for assistant messages that already contain provider-supplied reasoning content.
  - No hidden reasoning is exposed in UI beyond existing reasoning-summary behavior.
  - Non-Z.ai Chat Completions behavior stays compatible; providers that ignore unknown assistant fields are unaffected, or preservation is gated if required by tests.
- **Guardrails:**
  - Do not invent or synthesize reasoning content.
  - Do not persist raw secrets or raw full SSE chunks.
  - Do not route reasoning content into Responses API bodies unless a separate failing test proves need.
- **Verification:**
  - Add parser/body tests with synthetic Z.ai-style Chat Completions chunks.
  - `cargo test chat_completion_reasoning_content_emits_reasoning_summary`
  - `cargo test chat_ordered_conversation_replay_preserves_tool_boundaries`
  - `cargo test custom_provider_bodies`
  - Re-run live tool-loop smoke.

### 7. Final verification and documentation update

- **What:** Record final setup outcome and update docs only if shipped user guidance changes.
- **Where:** `docs/features/provider-authentication.md`, `README.md`, optionally `AGENTS_CUSTOM.MD` if repo-specific provider learning should be remembered after implementation.
- **Why:** Future setup should not require rediscovering Z.ai base URL and Chat Completions mode.
- **Acceptance criteria:**
  - Final report states whether code changes were needed.
  - Final report includes exact working provider id, base URL, model id, and commands run.
  - If docs changed, examples use env var placeholder only and no credentials.
- **Guardrails:**
  - Do not add Z.ai docs if no code/user-doc surface changed unless user asks for persistent docs.
  - Do not commit or print credentials.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test custom_provider`
  - `cargo test stream_parser`
  - Optional full suite if code changed provider/parser surfaces: `cargo test --quiet`

## Acceptance Criteria Summary

- `ZAI_API_KEY` remains only process env secret.
- Z.ai provider config uses `custom_providers.zai.base_url = "https://api.z.ai/api/coding/paas/v4"`.
- `use_responses_endpoint` remains false/absent.
- `magi-code --provider zai --model glm-5.2 --print "Reply with exactly: ok"` succeeds.
- Tool-loop smoke succeeds or produces exact error driving conditional code fix.
- Default tests remain credential-free.
- No real key appears in logs, docs, fixtures, sessions, or final report.

## Implementation Readiness

YES. Existing custom OpenAI-compatible provider path appears sufficient for initial setup. Code changes are gated on live catalog/chat/tool-loop failures with captured redacted evidence.

## Risks / Blockers

- **Blocked live proof:** current planning environment lacks `ZAI_API_KEY`; executor must run live checks in shell where key exists.
- **Catalog risk:** Z.ai Coding Plan `/models` shape unknown; affects `/model` discovery, not direct `--provider/--model` runtime.
- **Reasoning preservation risk:** Z.ai docs recommend preserving `reasoning_content` for tool use; current parser displays it but may not replay it. Live tool-loop decides if code change is required.
- **Quota/rate risk:** Z.ai docs mention supported-tool policy and peak rate limits; smoke prompts must stay tiny.
