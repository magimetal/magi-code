# Issue #242 Embedded BPE Token Counting Plan

## Objective
Fix GitHub issue #242: embedded BPE token counting, local/no provider round-trip, using `tiktoken-rs` `o200k_base` and `cl100k_base` tables through explicit `LazyLock<CoreBPE>` statics and `encode_ordinary` counting.

## Observed State
- `Cargo.toml` already has `tiktoken-rs = "0.12"`; dependency criterion already satisfied.
- `src/context/tokens.rs` owns context budget token projection and currently calls `tiktoken_rs::bpe_for_model`, `o200k_base_singleton`, and `encode_with_special_tokens`.
- `src/context/mod.rs` exports existing token APIs; no public API expansion needed.
- `src/agent/mod.rs` `RequestTokenProjectionCache` already consumes `project_provider_conversation_items_tokens` for agent-loop budget tracking.
- `src/context/tests/tokens.rs` has broad tokenizer/fallback tests but no hard-coded known-string counts for both `o200k_base` and `cl100k_base`.
- `tiktoken-rs 0.12.0` embeds `assets/cl100k_base.tiktoken` and `assets/o200k_base.tiktoken` with `include_str!` inside `tiktoken_ext/openai_public.rs`; no runtime table fetch required when using `cl100k_base()` / `o200k_base()`.

## Documentation Decision
- PRD: skipped. Existing GitHub issue has complete standalone enhancement scope and acceptance criteria; no new user-facing workflow or ambiguous product boundary.
- RFC: skipped. Implementation path is constrained by issue and reference implementation; no unresolved design options needing stakeholder choice.
- ADR: skipped. Change stays inside existing context-tokenization architecture and uses already-present dependency; no new subsystem, persistence/config format, or cross-package contract.

## Files To Change

### 1. `src/context/tokens.rs`
What:
- Add `use std::sync::LazyLock;` and import/use `tiktoken_rs::{CoreBPE, cl100k_base, o200k_base}`.
- Add two explicit crate-local statics:
  - `static O200K_BASE: LazyLock<CoreBPE> = LazyLock::new(|| o200k_base().expect("embedded o200k_base tokenizer table must load"));`
  - `static CL100K_BASE: LazyLock<CoreBPE> = LazyLock::new(|| cl100k_base().expect("embedded cl100k_base tokenizer table must load"));`
- Replace `tokenizer_for_provider_model` implementation so it returns `Option<&'static CoreBPE>` from those statics, not `bpe_for_model` and not `*_singleton`.
- Preserve OpenAI Codex provider gating unless implementation discovers other existing provider paths already depend on tokenizer projection.
- Implement explicit model-family selection helper, e.g. `tokenizer_family_for_model(model: &str) -> Option<TokenEncodingFamily>`:
  - `o200k_base`: `gpt-5*`, `gpt-4.1*`, `gpt-4o*`, `gpt-4.5*`, `o1*`, `o3*`, `o4*`, `codex-*`.
  - `cl100k_base`: legacy/current families known to use cl100k such as `gpt-4*`, `gpt-3.5-turbo*`, `text-embedding-3*`, `text-embedding-ada-002` when they do not match the o200k prefixes first.
  - Unknown families return `None` so fallback estimate behavior remains unchanged.
- Change all BPE counting from `encode_with_special_tokens(text)` to exact `encode_ordinary(text).len()` through `tokenizer_count_text_tokens` and `project_text_tokens`.
- Preserve nonzero aggregate-budget behavior only at existing non-BPE fallback/aggregate boundaries if a focused test proves callers require it; the BPE helper itself must match the reference implementation exactly and return `0` for empty text.

Why:
- Meets issue requirements for explicit lazy embedded tables, no special-token treatment, and model-family-aware selection without relying on provider/model helper defaults.

Acceptance criteria:
- No remaining `bpe_for_model`, `o200k_base_singleton`, `cl100k_base_singleton`, or `encode_with_special_tokens` references in `src/context/tokens.rs`.
- Both statics compile as `LazyLock<CoreBPE>` and are used by tokenizer selection.
- Unknown provider/model fallback tests still pass.

Guardrails:
- Do not change exported token API names in `src/context/mod.rs` unless a compile error forces it.
- Do not add network, filesystem, build-script, or runtime download behavior.
- Do not add broad provider refactors or async runtime changes.

Verification:
- `grep -n "bpe_for_model\|_singleton\|encode_with_special_tokens" src/context/tokens.rs` returns no matches.
- `cargo test --quiet context::tests::tokens`

### 2. `src/context/tests/tokens.rs`
What:
- Add focused known-string tests for both encodings. Use hard-coded expected counts, not self-derived counts.
- Add empty-string coverage for both encodings proving exact BPE count is `0`, matching `encode_ordinary("").len()`.
- Test public/internal path through `project_text_tokens(crate::providers::OPENAI_CODEX_PROVIDER, model, text)` so model-family selection and counting both execute.
- Add at least one `o200k_base` model case, e.g. `gpt-4o` or `gpt-5.5`.
- Add at least one `cl100k_base` model case, e.g. `gpt-4` or `gpt-3.5-turbo`.
- Include one regression string containing special-token-looking text such as `<|endoftext|>` and assert it is counted as ordinary text. This proves `encode_ordinary` path, not special token path.
- Add direct unit coverage for model-family mapping if helper is crate-private/test-visible, including first-match precedence: `gpt-4o` must select `o200k_base`, while `gpt-4` must select `cl100k_base`.

Why:
- Closes issue test requirement: known strings vs expected counts for both encodings and protects against returning to special-token counting.

Acceptance criteria:
- Tests fail if `encode_with_special_tokens` is restored for special-token-looking text.
- Tests fail if BPE counting reintroduces `.max(1)` and counts empty text as one token.
- Tests fail if `gpt-4o` maps to `cl100k_base` or `gpt-4` maps to `o200k_base`.
- Existing fallback and conversation-variant tests still pass.

Guardrails:
- Do not make tests depend on network, live providers, local auth, or mutable global state.
- Do not snapshot provider payloads or secret-like data.
- Avoid brittle giant fixtures; two or three short strings are enough.

Verification:
- `cargo test --quiet context::tests::tokens`
- `cargo test --quiet agent::tests::misc::request_token_projection_cache_tracks_incremental_turn_items` if exact test name exists; otherwise run `cargo test --quiet agent::tests::misc::request_token_projection_cache` with name filter adjusted from compiler output.

### 3. `src/agent/mod.rs` / `src/agent/tests/misc.rs`
What:
- Prefer no production changes. Agent loop already reads context token projections through `RequestTokenProjectionCache`.
- If existing agent cache test only covers fallback provider, add a narrow assertion or new small test proving OpenAI Codex + `gpt-4o`/`gpt-5.5` projection source remains `ContextUsageSource::TokenizerEstimate` through `RequestTokenProjectionCache::new` and `project_turn_items`.

Why:
- Verifies criterion 6: token counting remains available to agent-loop budget tracking after tokenizer refactor.

Acceptance criteria:
- Cache still returns tokenizer-backed source for OpenAI Codex model and fallback source for unknown providers.
- No provider network call is made.

Guardrails:
- Do not widen `RequestTokenProjectionCache` visibility beyond existing test needs.
- Do not change agent-loop behavior beyond tokenizer source/counting internals.

Verification:
- `cargo test --quiet agent::tests::misc`

### 4. `Cargo.toml` / `Cargo.lock`
What:
- No expected change. Confirm `tiktoken-rs = "0.12"` remains present.
- Only update lockfile if local Cargo requires it after source changes, which is not expected.

Why:
- Issue criterion 1 already satisfied; avoid dependency churn.

Acceptance criteria:
- `Cargo.toml` still includes `tiktoken-rs = "0.12"`.
- No unrelated dependency/version changes.

Guardrails:
- Do not add alternate tokenizer crates.
- Do not enable extra features unless required by compile errors.

Verification:
- `grep -n "tiktoken-rs" Cargo.toml Cargo.lock`

## Acceptance Criteria Mapping
1. `tiktoken-rs` dependency added: already satisfied in `Cargo.toml`; verify unchanged.
2. Both `o200k_base` and `cl100k_base` tables load via `LazyLock`: add explicit `LazyLock<CoreBPE>` statics in `src/context/tokens.rs`.
3. `encode_ordinary` used for counting: route all BPE text counting through exact `encode_ordinary(...).len()`; grep forbids `encode_with_special_tokens` in tokenizer module.
4. Model-family aware table selection: add explicit family matcher with o200k precedence over cl100k.
5. BPE tables embedded at compile time: use `tiktoken-rs` `o200k_base()` / `cl100k_base()` constructors; crate embeds table files with `include_str!`.
6. Token counting available to agent loop: preserve `project_provider_conversation_items_tokens` API and verify `RequestTokenProjectionCache` still uses tokenizer source.
7. Focused tests: add known-string count tests for both encodings plus special-token-looking ordinary-text regression.

## Risks / Unknowns
- Observed: `tiktoken-rs` constructors return `Result<CoreBPE>` and internally use embedded table assets.
- Inferred: `gpt-4` should map to `cl100k_base`; `gpt-4o` / `gpt-5` should map to `o200k_base`. Keep prefix ordering explicit to avoid `gpt-4o` matching generic `gpt-4` first.
- Unknown: exact expected counts for chosen known strings until implementation validates against reference implementation or upstream tokenizer once. Hard-code resulting constants in tests after validation; do not compute expected values from code under test.
- Risk: counts for existing budget logs may change because `encode_ordinary` treats special-token strings as normal text and exact BPE empty-string count is `0`. This is intended by issue; verify source selection and exact focused counts, not old aggregate totals.
- Out of scope: OpenAI-compatible/custom providers remain fallback unless implementation evidence shows existing tokenizer projections already cover them; issue only requires model-family awareness for current embedded BPE path.

## Implementation Sequence
1. Refactor `src/context/tokens.rs` statics and model-family selection.
2. Replace BPE counting with `encode_ordinary` in one helper.
3. Add known-string tests in `src/context/tests/tokens.rs`; include ordinary special-token-looking string.
4. Add or adjust agent cache test only if existing tests do not exercise tokenizer source through `RequestTokenProjectionCache`.
5. Run targeted tests, then broader check.
6. Remove any unused imports/helpers introduced by refactor.

## Verification Commands
```bash
grep -n "bpe_for_model\|_singleton\|encode_with_special_tokens" src/context/tokens.rs || true
grep -n "tiktoken-rs" Cargo.toml Cargo.lock
cargo test --quiet context::tests::tokens
cargo test --quiet agent::tests::misc
cargo test --quiet
cargo fmt --check
cargo clippy -- -D warnings
```

## Ready For Implementation
YES
