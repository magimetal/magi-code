# Issue #267 LSP Diagnostics Implementation Plan

## Objective

Implement opt-in LSP-backed live diagnostics: successful `write`/`hash_edit` edits sync changed files to language servers, wait briefly for fresh file diagnostics, append capped redacted diagnostics to the same tool result, and expose `diagnostics` + `references` tools.

## Evidence

- Observed: ADR-0047 exists and accepts self-contained blocking `src/lsp/` runtime, LSP-owned `Content-Length` framing, MCP stability boundary, opt-in settings, no raw server stream exposure (`docs/adr/0047-embedded-blocking-lsp-client-runtime.md`).
- Observed: PRD-0071 exists as Active and defines edit diagnostics injection plus diagnostics/references tools, opt-in defaults, caps, degradation, built-in language routes with command/args overrides, and docs surface (`docs/prd/0071-lsp-backed-live-diagnostics.md`).
- Observed: runtime is blocking/synchronous; async runtime changes require ADR (`src/AGENTS.md:46-55`).
- Observed: tool result mutation point is `src/agent/tool_lifecycle.rs:214-215`, before output event, session persistence, provider-visible compression, and subdir context discovery.
- Observed: `write` and `hash_edit` touched paths are already available through `ToolDispatchOutcome.touched_paths` from `src/tools/dispatch.rs:198-210`.
- Observed: settings integration points are `Settings` (`src/config/settings.rs:93-138`), `Default` (`140-165`), `SettingsWire` (`882-936`), construction (`963-985`), `update_raw_from_settings` (`1582-1728`), and validation near existing settings validation.
- Observed: tool registration path is static and requires updates through `src/tools/mod.rs`, `contract.rs`, `capability.rs`, `args.rs`, `dispatch.rs`, `runtime.rs`, `descriptions.rs`, `src/tool_display.rs`, and `prompts/tools/*.md`.

## Documentation Decisions

- PRD: created and activated at `docs/prd/0071-lsp-backed-live-diagnostics.md` for implementation handoff.
- ADR: created and accepted at `docs/adr/0047-embedded-blocking-lsp-client-runtime.md`.
- RFC: skipped. Architecture decision is final in ADR-0047; no unresolved approach tradeoff blocks implementation.

## Implementation Boundaries

### In Scope

- New crate-private `src/lsp/` module.
- LSP over stdio with `Content-Length: N\r\n\r\n<body>` framing.
- Lazy server spawn, full-document sync, publishDiagnostics cache, references query.
- Edit injection for successful `write`/`hash_edit` only.
- `diagnostics` and `references` built-in tools.
- Settings under `lsp` namespace.
- Fake LSP server tests and integration tests.
- README and feature docs.

### Out of Scope

- Async/Tokio.
- New Cargo binary target.
- LSP code actions, rename, formatting, hover, completion, semantic tokens.
- Multi-root workspaces.
- File watching for shell/external edits.
- Failing/rolling back edits because LSP is unavailable.
- Raw LSP stdout/stderr in provider context, sessions, hooks, or docs.

## Phase 0 — Governance Finalization

### 0.1 Move PRD-0071 to Active

**What:** Mark PRD-0071 Active when implementation begins; update PRD index.

**Where:**
- `docs/prd/0071-lsp-backed-live-diagnostics.md`
- `docs/prd/README.md`

**Why:** PRD lifecycle requires Active once committed scope enters implementation.

**Acceptance criteria:** PRD status and index status are both `Active`; revision history notes activation.

**Guardrails:** Do not change accepted ADR decision unless implementation discovers material architecture conflict; use new ADR if so.

**Verification:** `grep -n "0071\|Status" docs/prd/0071-lsp-backed-live-diagnostics.md docs/prd/README.md`.

## Phase 1 — Settings + LSP Module Skeleton

### 1.1 Add settings structs and defaults

**What:** Add top-level `lsp` settings with explicit defaults.

**Where:** `src/config/settings.rs`.

**Rust shape:**

```rust
pub type LspServersSettings = BTreeMap<String, LspServerConfig>;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct LspSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub inject_diagnostics_on_edit: bool,
    #[serde(default = "default_lsp_diagnostics_wait_ms")]
    pub diagnostics_wait_ms: u64,
    #[serde(default = "default_lsp_idle_shutdown_minutes")]
    pub idle_shutdown_minutes: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub servers: LspServersSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct LspServerConfig {
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_lsp_diagnostics_wait_ms() -> u64 { 2_000 }
fn default_lsp_idle_shutdown_minutes() -> u64 { 10 }

impl Default for LspSettings { ... }
impl LspSettings { pub fn is_default(&self) -> bool { self == &Self::default() } }
```

**Integration points:**
- Add `pub lsp: LspSettings` to `Settings` near `mcp_servers` or `tools` (`src/config/settings.rs:124-129` vicinity).
- Add default construction in `impl Default for Settings` (`140-165`).
- Add `lsp: LspSettings` to `SettingsWire` (`882-936`).
- Add `lsp: wire.lsp` to deserialize construction (`963-985`).
- Add serialization in `update_raw_from_settings`: `let lsp = serde_json::to_value(&settings.lsp)?;`; insert/remove top-level `"lsp"` based on `is_default()`.
- Add validation: if `diagnostics_wait_ms == 0`, reject; cap at 30_000 ms. If `idle_shutdown_minutes == 0`, reject; cap at 240. Reject blank server keys, blank `command`, and server names containing `__`.
- First release routes only built-in extensions to known server keys. `servers` overrides command/args for default route keys (`rust-analyzer`, `typescript-language-server`, `pyright-langserver`, `gopls`). Arbitrary new extension/language routing is deferred unless a later implementation adds explicit route settings and updates PRD/docs.

**Why:** Non-secret opt-in config is required before runtime construction.

**Acceptance criteria:** Missing `lsp` deserializes to disabled defaults; configured server deserializes and serializes canonically; invalid wait/idle/command rejected.

**Guardrails:** No env map for v1; prevents secrets in settings being passed to server. Do not pass provider keys to servers.

**Verification:** Focused settings tests in `src/config/settings.rs`; schema generation test if present; `cargo test --quiet config::settings` or focused test names.

### 1.2 Add `src/lsp/` module skeleton

**What:** Create self-contained LSP runtime files and crate-private module declaration.

**Where:**
- `src/lsp/mod.rs`
- `src/lsp/manager.rs`
- `src/lsp/client.rs`
- `src/lsp/stdio.rs`
- `src/lsp/sync.rs`
- `src/lsp/diagnostics.rs`
- `src/lsp/queries.rs`
- `src/lib.rs` or source root module declaration location, keep crate-private.

**Why:** ADR-0047 requires isolated LSP boundary and no MCP transport coupling.

**Acceptance criteria:** Empty module compiles; no public API exported from `src/lib.rs` beyond crate internal use.

**Guardrails:** Do not modify `src/mcp/stdio.rs` to support LSP. Do not create shared transport before LSP tests prove need.

**Verification:** `cargo check` after skeleton compiles.

## Phase 2 — LSP Protocol, Stdio Transport, and Client

### 2.1 Implement LSP protocol models in `src/lsp/mod.rs` and submodules

**What:** Define minimal protocol types needed for initialize, shutdown, document sync, diagnostics, and references.

**Where:** `src/lsp/mod.rs`, `src/lsp/diagnostics.rs`, `src/lsp/queries.rs`, `src/lsp/sync.rs`.

**Key signatures:**

```rust
pub(crate) const MAX_INJECTED_DIAGNOSTICS: usize = 20;
pub(crate) const MAX_INJECTED_DIAGNOSTICS_BYTES: usize = 2 * 1024;
pub(crate) const MAX_TOOL_DIAGNOSTICS: usize = 200;
pub(crate) const MAX_REFERENCES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct DocumentUri(String);

impl DocumentUri {
    pub(crate) fn from_path(path: &Path) -> anyhow::Result<Self>;
    pub(crate) fn to_file_path(&self) -> anyhow::Result<PathBuf>;
    pub(crate) fn as_str(&self) -> &str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum DiagnosticSeverity { Error = 1, Warning = 2, Information = 3, Hint = 4 }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LspRange { pub start: LspPosition, pub end: LspPosition }
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LspPosition { pub line: u32, pub character: u32 }

#[derive(Debug, Clone)]
pub(crate) struct LspDiagnostic {
    pub(crate) severity: Option<DiagnosticSeverity>,
    pub(crate) code: Option<String>,
    pub(crate) source: Option<String>,
    pub(crate) message: String,
    pub(crate) range: LspRange,
}

#[derive(Debug, Clone)]
pub(crate) struct ReferenceLocation {
    pub(crate) path: PathBuf,
    pub(crate) range: LspRange,
}
```

**Why:** Minimal types keep protocol edge isolated and avoid external LSP dependency.

**Acceptance criteria:** serde fixtures parse publishDiagnostics and references response; line/column conversion is stable and 1-based in output formatting.

**Guardrails:** Do not model unsupported LSP features. Keep raw JSON only at protocol edge.

**Verification:** Unit tests with JSON fixtures for diagnostics notification, location response, and URI/path round trip.

### 2.2 Implement `src/lsp/stdio.rs` transport

**What:** Blocking stdio transport with LSP `Content-Length` codec, reader thread, pending response routing, bounded stderr capture, filtered environment, kill-on-drop.

**Key structs/functions:**

```rust
pub(crate) struct LspStdioTransport {
    writer: Arc<Mutex<BufWriter<ChildStdin>>>,
    child: Arc<Mutex<Child>>,
    reader: Option<JoinHandle<()>>,
    stderr: Arc<Mutex<BoundedBuffer>>,
    pending: Arc<Mutex<HashMap<RequestId, SyncSender<anyhow::Result<JsonRpcResponse>>>>>,
    notifications: Receiver<JsonRpcNotification>,
}

impl LspStdioTransport {
    pub(crate) fn spawn(config: &LspServerConfig, cwd: &Path) -> anyhow::Result<Self>;
    pub(crate) fn request(&self, method: &str, params: Value, timeout: Duration, cancellation: &AgentCancellation) -> anyhow::Result<Value>;
    pub(crate) fn notify(&self, method: &str, params: Value) -> anyhow::Result<()>;
    pub(crate) fn try_recv_notification(&self) -> Option<JsonRpcNotification>;
    pub(crate) fn stderr_summary(&self) -> String;
    pub(crate) fn shutdown(&self, timeout: Duration);
}

fn write_lsp_message(writer: &mut dyn Write, value: &Value) -> anyhow::Result<()>;
fn read_lsp_message(reader: &mut dyn BufRead) -> anyhow::Result<Value>;
fn parse_content_length_header(headers: &str) -> anyhow::Result<usize>;
```

**Reuse pattern:** Mirror MCP child spawn/env/kill-on-drop patterns, including `env_clear` + restore minimal `PATH`, and `terminate_child_tree_and_wait` from `src/tools/process.rs`.
- Reader thread must parse responses, notifications, and server-to-client requests. Unsupported inbound requests get JSON-RPC `-32601 Method not found`; `workspace/configuration` returns empty/default config; `window/workDoneProgress/create` returns null success. Add fake-server test that sends a request during initialize and proves no hang.
- Spawn must use `env_clear`, restore only minimal `PATH`, set `process_group(0)` on Unix before spawn, and call `terminate_child_tree_and_wait` on shutdown/drop. Tests must prove `OPENAI_API_KEY`, `MC_API_KEY`, `ANTHROPIC_API_KEY`, bearer/token-looking env vars are absent from fake server env.
- Timeouts: edit injection uses `diagnostics_wait_ms` as total LSP budget including spawn/initialize/sync/wait. Non-edit query requests use bounded request timeout derived from settings, max 30s. Shutdown/exit uses a short fixed timeout and then process-tree termination.

**Why:** LSP requires `Content-Length` framing; MCP current stdio research found newline-delimited JSON, so LSP cannot reuse MCP framing assumption.

**Acceptance criteria:** transport reads/writes exact LSP framing; handles partial reads; rejects oversized headers/body; stderr bounded; child killed on drop.

**Guardrails:** No raw stderr/stdout returned to provider. Sanitized one-line spawn diagnostics only in local logs/tool errors when necessary.

**Verification:** Unit tests for header parse, exact bytes, malformed headers, bounded body, fake server spawn, drop cleanup.

### 2.3 Implement `src/lsp/client.rs`

**What:** Blocking LSP client over transport: initialize, initialized notification, shutdown/exit, didOpen/didChange, drain diagnostics, references.

**Key signatures:**

```rust
pub(crate) struct LspClient {
    server_id: String,
    language_id: String,
    transport: LspStdioTransport,
    diagnostics: DiagnosticsStore,
    versions: DocumentVersions,
    workspace_root: PathBuf,
}

impl LspClient {
    pub(crate) fn start(server_id: String, config: &LspServerConfig, workspace_root: &Path, language_id: String) -> anyhow::Result<Self>;
    pub(crate) fn sync_full_document(&mut self, path: &Path, text: String, deadline: Instant, cancellation: &AgentCancellation) -> anyhow::Result<(DocumentVersion, Instant)>;
    pub(crate) fn wait_for_fresh_diagnostics(&mut self, path: &Path, min_version: DocumentVersion, sync_started_at: Instant, deadline: Instant, cancellation: &AgentCancellation) -> Option<Vec<LspDiagnostic>>;
    pub(crate) fn diagnostics_for_path(&mut self, path: &Path) -> Vec<LspDiagnostic>;
    pub(crate) fn workspace_diagnostics_summary(&mut self, limit: usize) -> DiagnosticsSummary;
    pub(crate) fn references(&mut self, path: &Path, position: LspPosition, include_declaration: bool, limit: usize, timeout: Duration, cancellation: &AgentCancellation) -> anyhow::Result<Vec<ReferenceLocation>>;
    pub(crate) fn shutdown(self);
    fn drain_notifications(&mut self);
}
```

**Why:** Client owns per-server protocol semantics and document state.

**Acceptance criteria:** fake server handshake completes; didOpen first sync then didChange subsequent sync; diagnostics notification updates store; inbound server request during initialize gets safe response; references maps URIs to paths.

**Guardrails:** Full-document sync only; no incremental diff. No server stdout/stderr exposure. No blocking operation may exceed its deadline when cancellation is set.

**Verification:** Fake server tests for initialize/initialized/inbound request response/didOpen/didChange/publishDiagnostics/references/shutdown/slow initialize/cancellation.

## Phase 3 — Diagnostics Store, Sync, Queries, and Manager

### 3.1 Implement diagnostics store in `src/lsp/diagnostics.rs`

**What:** Cache latest diagnostics per file URI with freshness/version metadata and formatting helpers.

**Key signatures:**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct DocumentVersion(pub(crate) i32);

#[derive(Debug, Default, Clone)]
pub(crate) struct DiagnosticsStore {
    by_uri: BTreeMap<DocumentUri, DiagnosticSnapshot>,
}

#[derive(Debug, Clone)]
pub(crate) struct DiagnosticSnapshot {
    pub(crate) version: Option<DocumentVersion>,
    pub(crate) received_at: Instant,
    pub(crate) diagnostics: Vec<LspDiagnostic>,
}

impl DiagnosticsStore {
    pub(crate) fn update(&mut self, uri: DocumentUri, version: Option<DocumentVersion>, diagnostics: Vec<LspDiagnostic>, received_at: Instant);
    pub(crate) fn fresh_for(&self, uri: &DocumentUri, min_version: DocumentVersion, sync_started_at: Instant) -> Option<&DiagnosticSnapshot>;
    pub(crate) fn latest_for(&self, uri: &DocumentUri) -> Option<&DiagnosticSnapshot>;
    pub(crate) fn summary(&self, limit: usize) -> DiagnosticsSummary;
}

pub(crate) fn format_injected_diagnostics(server: &str, path: &Path, diagnostics: &[LspDiagnostic]) -> String;
pub(crate) fn format_diagnostics_tool(path: Option<&Path>, summary: DiagnosticsSummary) -> String;
```

**Formatting rules:**
- Injection header: `DIAGNOSTICS (<server>, <relative-path>):`.
- Errors then warnings; omit info/hint for injected block.
- Max 20 diagnostics; max ~2KB appended; deterministic truncation line.
- Sanitize final string with `crate::output::redact_sensitive_text` before appending or returning.

**Why:** Freshness prevents stale diagnostics misleading provider; caps prevent token bloat.

**Acceptance criteria:** stale version ignored for injection; unversioned diagnostics accepted only when `received_at >= sync_started_at`; latest-wins update; formatting orders errors before warnings; caps and truncation counts correct; redaction test covers secret-like text.

**Guardrails:** Never emit empty diagnostics placeholder. No raw JSON in provider output.

**Verification:** Unit tests for severity ordering, version freshness, older unversioned diagnostic rejection, byte cap at UTF-8 boundary, redaction.

### 3.2 Implement document sync helpers in `src/lsp/sync.rs`

**What:** Map path extensions to server/language IDs and build text sync params.

**Key signatures:**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LanguageRoute {
    pub(crate) server_id: String,
    pub(crate) language_id: String,
}

pub(crate) fn route_for_path(path: &Path, settings: &LspSettings) -> Option<LanguageRoute>;
pub(crate) fn default_servers() -> BTreeMap<String, LspServerConfig>;
pub(crate) fn language_id_for_path(path: &Path) -> Option<&'static str>;
pub(crate) fn read_text_for_sync(path: &Path) -> anyhow::Result<String>;
```

**Default language routes:**
- Rust: `.rs` -> `rust`, server `rust-analyzer` command `rust-analyzer`.
- TypeScript/JavaScript: `.ts`, `.tsx`, `.js`, `.jsx` -> `typescript`/`javascript`, server `typescript-language-server --stdio`.
- Python: `.py` -> `python`, server `pyright-langserver --stdio`.
- Go: `.go` -> `go`, server `gopls`.

**Why:** First release needs pragmatic language mapping without broad custom routing.

**Acceptance criteria:** supported extensions route; unsupported extensions no-op; user `servers` overrides command/args for matching default server keys only; arbitrary new extension/language routing remains deferred and documented.

**Guardrails:** Do not shell-expand args. Do not scan workspace for config. Read only touched files that are successful, file-like, and inside workspace root. LSP v1 never syncs outside `workspace_root` even if write/hash_edit absolute paths are enabled.

**Verification:** Unit tests for route mapping, configured override, unsupported extension, and outside-root absolute write no-sync behavior.

### 3.3 Implement references helpers in `src/lsp/queries.rs`

**What:** Build/query LSP `textDocument/references` and format bounded references.

**Key signatures:**

```rust
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReferencesArgs {
    pub(crate) path: String,
    pub(crate) line: u32,
    pub(crate) column: u32,
    #[serde(default)]
    pub(crate) include_declaration: bool,
    pub(crate) limit: Option<usize>,
}

impl ReferencesArgs { pub(crate) fn validate(self) -> anyhow::Result<Self>; }

pub(crate) fn format_references(locations: &[ReferenceLocation], limit: usize, workspace_root: &Path) -> String;
```

**Why:** Query tool needs compact provider-friendly reference sites for dead-code verification.

**Acceptance criteria:** line/column are 1-based provider input/output and converted to/from LSP 0-based UTF-16 code units using current file text; output uses `path:line:column`; truncation count included.

**Guardrails:** Path must pass existing `resolve_existing_path` policy before query. Default `include_declaration=false`. Query-before-edit must route/start server and full-sync target file before `textDocument/references`.

**Verification:** Unit tests for arg validation, UTF-16 coordinate conversion with non-ASCII text, output cap, query-before-edit sync.

### 3.4 Implement manager in `src/lsp/manager.rs`

**What:** Session-scoped LSP manager with lazy spawn, warm reuse, idle shutdown, respawn cap, sync + diagnostics injection, tools API.

**Key signatures:**

```rust
pub(crate) struct LspManager {
    settings: LspSettings,
    workspace_root: PathBuf,
    servers: Mutex<BTreeMap<String, ManagedServer>>,
}

struct ManagedServer {
    route: LanguageRoute,
    client: Option<LspClient>,
    respawns: u8,
    disabled_for_session: bool,
    last_used: Instant,
    notice_emitted: bool,
}

pub(crate) struct EditDiagnosticsRequest<'a> {
    pub(crate) path: &'a Path,
    pub(crate) content: String,
}

impl LspManager {
    pub(crate) fn new(settings: LspSettings, workspace_root: PathBuf) -> Self;
    pub(crate) fn is_enabled(&self) -> bool;
    pub(crate) fn inject_diagnostics_on_edit(&self) -> bool;
    pub(crate) fn edit_budget(&self) -> Duration;
    pub(crate) fn sync_and_wait_diagnostics(&self, request: EditDiagnosticsRequest<'_>, deadline: Instant, cancellation: &AgentCancellation) -> Option<String>;
    pub(crate) fn diagnostics_tool(&self, path: Option<&Path>, limit: usize, cancellation: &AgentCancellation) -> anyhow::Result<String>;
    pub(crate) fn references_tool(&self, path: &Path, line: u32, column: u32, include_declaration: bool, limit: usize, cancellation: &AgentCancellation) -> anyhow::Result<String>;
    pub(crate) fn shutdown_idle(&self);
    pub(crate) fn shutdown_all(&self);
}
```

**Behavior:**
- If `settings.enabled=false`, return `None` for injection and a concise disabled message for query tools.
- If no route for path, no-op injection.
- Spawn lazily. On spawn failure/crash/timeout, do not fail edit.
- `diagnostics_wait_ms` is the total edit-injection LSP budget, not only post-sync wait.
- Respawn at most 2 times per server per session; then disable server until session end.
- `diagnostics(path)` before any edit returns `no cached diagnostics for <path>; run after edit or use project checks` rather than claiming no errors. `references` before edit starts/syncs the server for that file.
- `sync_and_wait_diagnostics` reads no external stdout/stderr and appends only redacted formatted diagnostics when fresh result arrives.

**Why:** Manager centralizes degradation and session lifetime behavior.

**Acceptance criteria:** lazy spawn on first matching edit; warm reuse; idle shutdown; respawn cap; missing server degrades silently for edit; query-before-edit semantics are deterministic; tool errors are sanitized and actionable.

**Guardrails:** Keep lock hold time short; never hold manager mutex while blocking on provider output or session persistence. Do not share manager across subagent sessions in v1 unless explicitly wired later.

**Verification:** Manager tests using fake clients or fake server process: spawn, reuse, idle, respawn cap, disabled setting, unsupported extension, cached diagnostics absence, references-before-edit sync.

## Phase 4 — Wire LSP Manager Into Runtime

### 4.1 Store LSP manager in `ToolRuntime`

**What:** Add optional `LspManager` to tool runtime so lifecycle injection and tools share session state.

**Where:** `src/tools/runtime.rs`.

**Likely shape:**

```rust
pub(crate) struct ToolRuntime {
    // existing fields
    lsp_manager: Option<Arc<LspManager>>,
}

impl ToolRuntime {
    pub(crate) fn lsp_manager(&self) -> Option<Arc<LspManager>>;
    pub(crate) fn diagnostics(&self, args: DiagnosticsArgs) -> anyhow::Result<ToolResult>;
    pub(crate) fn references(&self, args: ReferencesArgs) -> anyhow::Result<ToolResult>;
}
```

**Construction:** Target `ToolRuntime::new_with_full_settings_and_mcp` (`src/tools/runtime.rs:166-190`). Add `lsp_manager: None` in `new_with_settings`, then after `let mut runtime = Self::new_with_settings(cwd, settings.tools)?;`, initialize `runtime.lsp_manager = Some(Arc::new(LspManager::new(settings.lsp.clone(), runtime.cwd_canonical.clone())))` when `settings.lsp.enabled`; disabled default stays `None`. Preserve existing MCP construction and `view_image_custom_providers` assignment.

**Lifecycle:** Prefer `LspManager` process cleanup in its own `Drop`; if adding `Drop for ToolRuntime`, account for `ToolRuntime: Clone` and only shut down shared `Arc<LspManager>` when this is the last owner, or use explicit session teardown. Call `shutdown_idle()` from LSP entry points before/after use so idle servers are reaped even in long sessions.

**Why:** LSP state must persist across edit and query tools in one session and must not leak child processes.

**Acceptance criteria:** disabled default means no manager and no spawn; enabled creates manager but still lazy-spawns server only on matching operation; idle shutdown and ToolRuntime drop reap children.

**Guardrails:** Do not make global static manager. Do not share across cwd roots.

**Verification:** Runtime construction tests for default disabled and enabled-lazy-no-spawn; drop/idle tests proving fake server process exits.

### 4.2 Inject diagnostics at exact tool lifecycle point

**What:** Mutate successful `write`/`hash_edit` tool result content before output event/session/provider continuation.

**Where:** `src/agent/tool_lifecycle.rs:214-215`.

**Patch shape:**

```rust
let mut result = dispatch_outcome.result;
let touched_paths = dispatch_outcome.touched_paths;
maybe_append_lsp_diagnostics(tools, &call.name, &mut result, &touched_paths, &context.cancellation);
```

Add helper near lifecycle code:

```rust
fn maybe_append_lsp_diagnostics(
    tools: Option<&ToolRuntime>,
    tool_name: &str,
    result: &mut ToolResult,
    touched_paths: &[TouchedPath],
    cancellation: &AgentCancellation,
) {
    if !result.success { return; }
    if tool_name != tool_name::WRITE && tool_name != tool_name::HASH_EDIT { return; }
    let Some(manager) = tools.and_then(ToolRuntime::lsp_manager) else { return; };
    if !manager.is_enabled() || !manager.inject_diagnostics_on_edit() { return; }
    let deadline = Instant::now() + manager.edit_budget();
    for touched in touched_paths.iter().filter(|p| {
        matches!(p.kind, TouchedPathKind::Write | TouchedPathKind::HashEdit)
            && p.success
            && p.inside_root
            && !p.is_dir
    }) {
        let path = &touched.canonical;
        let Ok(content) = std::fs::read_to_string(path) else { continue; };
        if let Some(block) = manager.sync_and_wait_diagnostics(EditDiagnosticsRequest { path, content }, deadline, cancellation) {
            if !block.trim().is_empty() {
                result.content.push_str("\n\n");
                result.content.push_str(&block);
            }
        }
    }
}
```

**Guard conditions:**
- Tool name is canonical `write`/`hash_edit` only.
- `result.success == true`.
- `touched_paths` entry has `kind` Write/HashEdit, `success=true`, `inside_root=true`, `is_dir=false`.
- `settings.lsp.enabled == true` and `inject_diagnostics_on_edit == true`.
- File can be read as UTF-8 text; otherwise no-op.
- LSP returns fresh diagnostics before total edit budget deadline; otherwise no-op.

**Why:** Existing downstream flow persists and sends mutated content without new session event type.

**Acceptance criteria:** OutputEvent::ToolResult, SessionEventKind::ToolResult JSONL, provider-visible tool output, and replay all include diagnostics block only when appended.

**Guardrails:** Edits never fail due to LSP; helper catches/logs nothing provider-visible except formatted diagnostics. Do not change write/hash_edit success or metadata. Do not sync absolute paths outside workspace root even when write/hash_edit allows them.

**Verification:** Lifecycle tests with fake manager proving append path, disabled path, timeout path, failure path, cancellation path, and outside-root absolute write path keep original content.

## Phase 5 — Built-in Tools Registration

### 5.1 Add args and contracts

**What:** Add `diagnostics` and `references` tool constants and args.

**Where:**
- `src/tools/contract.rs`: `tool_name::{DIAGNOSTICS, REFERENCES}`; `arg_key::{LINE, COLUMN, INCLUDE_DECLARATION}`; display/metadata labels for diagnostics count, server, references.
- `src/tools/args.rs`: `DiagnosticsArgs`, `ReferencesArgs`, constants for limits.

**Args shape:**

```rust
pub(crate) const DIAGNOSTICS_DEFAULT_LIMIT: usize = 50;
pub(crate) const DIAGNOSTICS_MAX_LIMIT: usize = 200;
pub(crate) const REFERENCES_DEFAULT_LIMIT: usize = 50;
pub(crate) const REFERENCES_MAX_LIMIT: usize = 100;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiagnosticsArgs {
    pub(crate) path: Option<String>,
    pub(crate) limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReferencesArgs {
    pub(crate) path: String,
    pub(crate) line: u32,
    pub(crate) column: u32,
    #[serde(default)]
    pub(crate) include_declaration: bool,
    pub(crate) limit: Option<usize>,
}
```

**Why:** Provider schema and dispatcher require static typed args.

**Acceptance criteria:** args reject empty path, zero line/column, limit > max; diagnostics path optional.

**Guardrails:** Do not call tool `lsp_diagnostics`; PRD names are `diagnostics` and `references`.

**Verification:** Args validation unit tests.

### 5.2 Register capabilities and schemas

**What:** Add capabilities and provider schemas.

**Where:** `src/tools/capability.rs`.

**Required changes:**
- Add enum variants `Diagnostics`, `References`.
- Add both to `ALL_TOOL_CAPABILITIES` for dispatcher/schema completeness.
- Do not add to unconditional `MVP_TOOL_CAPABILITIES` while `lsp.enabled=false` by default. Add a settings-aware tool-definition path that includes diagnostics/references only when LSP is enabled, or explicitly pass enabled LSP capabilities from `ToolRuntime` into provider tool construction. Dispatcher may still return disabled guidance for stale/replayed calls.
- Add `canonical_name`, `parameters_json`, `output constraints`, and any aliases none.
- Schema:
  - `diagnostics`: optional `path`, optional `limit` integer `1..=200`.
  - `references`: required `path`, `line`, `column`; optional `include_declaration`; optional `limit` integer `1..=100`.

**Why:** Providers need tool definitions when LSP is enabled, without paying default-off schema/token cost.

**Acceptance criteria:** Tool definitions JSON includes both tools when `lsp.enabled=true` and omits them when disabled; stale calls still dispatch safely if received.

**Guardrails:** No unconditional default-off prompt/tool schema growth without explicit test-backed token-budget decision.

**Verification:** Existing tool definition snapshot/schema tests updated or new assertions for enabled/disabled settings.

### 5.3 Add prompt templates and descriptions

**What:** Add provider-visible tool docs.

**Where:**
- `prompts/tools/diagnostics.md`
- `prompts/tools/references.md`
- `src/tools/descriptions.rs` include_str match.

**diagnostics prompt:** Explain latest LSP diagnostics, optional safe path, bounded workspace summary, requires configured LSP for useful data.

**references prompt:** Explain path + 1-based line/column query, `include_declaration` default false, use for dead-code/reference verification.

**Why:** Provider needs concise instructions to call tools correctly.

**Acceptance criteria:** Tool descriptions loaded; no prompt AGENTS file currently present, follow existing prompt pattern.

**Guardrails:** Do not promise compiler-authoritative results when LSP disabled/stale.

**Verification:** `cargo test --quiet` prompt/tool description tests if present; `cargo check` catches missing include.

### 5.4 Dispatch, runtime, and display

**What:** Route tools through runtime and render metadata.

**Where:**
- `src/tools/mod.rs`: module declarations if adding `lsp_tools.rs`.
- `src/tools/dispatch.rs`: match `ToolCapability::Diagnostics` and `References`.
- `src/tools/runtime.rs`: implement runtime methods using `resolve_existing_path` / `ExistingPathPolicy`.
- `src/tool_display.rs`: add metadata lines, labels, result summaries.

**Runtime methods:**

```rust
pub(crate) fn diagnostics(&self, args: DiagnosticsArgs) -> anyhow::Result<ToolResult>;
pub(crate) fn references(&self, args: ReferencesArgs) -> anyhow::Result<ToolResult>;
```

**Path safety:**
- `diagnostics(path=Some)` uses `resolve_existing_path` with existing file policy.
- `diagnostics(path=None)` returns bounded workspace summary from manager.
- `references` requires existing file path under cwd/root.

**Why:** Query tools must respect same cwd/root trust boundary as read/grep.

**Acceptance criteria:** Outside-cwd path rejected; disabled LSP returns success with concise message or structured failure per current tool conventions; outputs redacted and capped.

**Guardrails:** No cwd/root widening. No server env exposure. No raw stderr/stdout in content/metadata.

**Verification:** Tool integration tests for disabled, path rejection, fake server diagnostics, references cap.

## Phase 6 — Integration Tests and Fake LSP Server

### 6.1 Add fake LSP server test helper

**What:** Build test-only fake LSP server as helper script or current test executable subcommand pattern, not new Cargo binary.

**Where:**
- Preferred: `tests/support/fake_lsp_server.py` if existing tests run scripts, or Rust test helper that spawns `python3 -u` with inline script.
- Integration tests under `tests/lsp_diagnostics.rs` or focused module tests in `src/lsp/*`.

**Why:** Need deterministic LSP behavior without requiring rust-analyzer/pyright installed.

**Fake server behavior:**
- Read/write LSP `Content-Length` framing.
- Respond to `initialize`, accept `initialized`.
- On `textDocument/didOpen`/`didChange`, publish diagnostics for configurable path/message/version.
- Respond to `textDocument/references` with configured locations.
- Support modes: no diagnostics, delayed diagnostics, stale diagnostics, crash after initialize, malformed response.
- Send inbound server-to-client request during initialize.
- Report environment variables seen by fake server.
- Spawn child/grandchild process for cleanup tests.

**Acceptance criteria:** Tests do not require network or language server binaries.

**Guardrails:** Do not add new Cargo binary target. Avoid long sleeps; use small timeouts and channels.

**Verification:** `cargo test --quiet lsp`.

### 6.2 Test edit → diagnostics injection

**What:** Prove successful edit result content gets diagnostics block before provider-visible flow.

**Where:** Existing agent/tool lifecycle tests or new integration test around `execute_tool_call` if accessible.

**Cases:**
- `write` success + fresh diagnostic -> content includes `DIAGNOSTICS` block.
- `hash_edit` success + fresh diagnostic -> content includes block.
- `write` success + no fresh diagnostic before deadline -> original content unchanged.
- LSP disabled -> original content unchanged and no spawn.
- Missing server/crash/stale diagnostics/slow initialize/cancelled request -> original success preserved within budget.
- Absolute write outside cwd/root with LSP enabled -> edit succeeds, no sync, no diagnostics block.
- Diagnostics block is redacted and capped.

**Acceptance criteria:** All cases pass deterministically.

**Guardrails:** Do not assert exact rust-analyzer text; fake server controls text.

**Verification:** Focused tests plus `cargo test --quiet`.

### 6.3 Test query tools and safety

**What:** Verify `diagnostics` and `references` tools.

**Cases:**
- `diagnostics` with safe path returns cached file diagnostics or explicit no-cache message.
- `diagnostics` without path returns bounded workspace summary.
- `references` before edit starts/syncs target file and returns path:line:column entries; declaration excluded by default.
- `references` outside cwd/root rejected.
- Disabled LSP returns concise configured-disabled result.
- Redaction removes secret-looking values.

**Acceptance criteria:** Tool outputs are bounded, redacted, deterministic, and metadata is safe.

**Guardrails:** No raw server output in metadata.

**Verification:** `cargo test --quiet diagnostics`, `cargo test --quiet references`, and `cargo test --quiet lsp`.

### 6.4 Test process, timeout, and protocol hardening

**What:** Verify non-happy-path LSP runtime behavior.

**Cases:**
- Fake server sends inbound request during initialize; client responds and does not hang.
- Fake server sees only allowlisted env (`PATH` if present), no provider/auth/token vars.
- Fake server child/grandchild is reaped on ToolRuntime drop or manager shutdown.
- Slow initialize/sync/references/shutdown obey timeouts and cancellation.
- Diagnostics with omitted version older than current sync are not injected.
- UTF-16 coordinate conversions work for non-ASCII text.

**Acceptance criteria:** No zombie process, no leaked env secret, no unbounded wait, no stale unversioned diagnostic injection.

**Guardrails:** Keep sleeps small and deterministic.

**Verification:** `cargo test --quiet lsp`.

### 6.5 Regression tests for MCP stability

**What:** Prove LSP implementation did not alter MCP stdio behavior.

**Where:** Existing MCP tests; add one no-op regression if changed shared JSON-RPC structs.

**Acceptance criteria:** Existing MCP tests pass unchanged. If any JSON-RPC struct is reused, add fixture showing MCP request/response still serializes/deserializes identically. MCP newline-delimited stdio framing remains untouched.

**Guardrails:** Do not refactor MCP transport in same PR unless unavoidable.

**Verification:** `cargo test --quiet mcp` and full suite.

## Phase 7 — Documentation

### 7.1 README settings and tool docs

**What:** Add user-facing LSP setup, settings example, and tool list entries.

**Where:** `README.md`.

**Content:**

```json
{
  "lsp": {
    "enabled": true,
    "inject_diagnostics_on_edit": true,
    "diagnostics_wait_ms": 2000,
    "idle_shutdown_minutes": 10,
    "servers": {
      "rust-analyzer": { "command": "rust-analyzer", "args": [] },
      "typescript-language-server": { "command": "typescript-language-server", "args": ["--stdio"] }
    }
  }
}
```

**Why:** Feature is opt-in and requires language servers installed.

**Acceptance criteria:** README mentions disabled default, install requirements, caps, degradation, diagnostics/references tools.

**Guardrails:** Do not imply LSP replaces `cargo check`/test verification.

**Verification:** Manual doc review; `grep -n "lsp\|diagnostics\|references" README.md`.

### 7.2 Add feature doc

**What:** New focused doc.

**Where:** `docs/features/lsp-diagnostics.md`.

**Sections:**
- Overview.
- Enablement and settings.
- Supported language defaults.
- Edit injection behavior.
- `diagnostics` tool.
- `references` tool.
- Limits and caps.
- Degradation/failure behavior.
- Privacy/redaction boundaries.
- Troubleshooting missing server/indexing delay.

**Why:** Avoid bloating README while documenting operational detail.

**Acceptance criteria:** Doc cross-links PRD-0071 and ADR-0047.

**Guardrails:** No secrets or real paths from user machine.

**Verification:** `test -f docs/features/lsp-diagnostics.md` and markdown link sanity via grep.

### 7.3 Update existing feature docs

**What:** Add LSP notes to safety/interface docs.

**Where:**
- `docs/features/tools-and-safety.md`
- `docs/features/commands-and-interfaces.md`

**Why:** Tool surfaces and safety guarantees changed.

**Acceptance criteria:** Tool list includes diagnostics/references; safety doc states cwd/root validation, redaction, no raw server streams, no edit failure from LSP.

**Guardrails:** Do not document unsupported code actions/rename/formatting.

**Verification:** `grep -n "diagnostics\|references\|LSP" docs/features/tools-and-safety.md docs/features/commands-and-interfaces.md`.

## Phase 8 — Final Verification and PR Prep

### 8.1 Run full checks

**What:** Run standard repo verification.

**Commands:**

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

**Why:** Feature touches settings, tools, agent lifecycle, child processes, docs.

**Acceptance criteria:** All commands pass, or failures are documented as pre-existing with evidence.

**Guardrails:** Use `cargo test --quiet` per AGENTS_CUSTOM to avoid bounded-output broken pipe.

### 8.2 Manual smoke with real language server

**What:** Optional but recommended local validation with isolated `MC_HOME` and rust-analyzer.

**Steps:**
1. Create temp Rust project.
2. Enable `lsp.enabled=true` and rust-analyzer server.
3. Use `write` or `hash_edit` to introduce type error.
4. Confirm diagnostics block appears before next provider turn.
5. Fix error; confirm updated/no diagnostics.
6. Run `diagnostics` and `references` tools.

**Why:** Fake server proves protocol; real server proves operational behavior.

**Acceptance criteria:** Smoke result recorded in PR notes; if not run, note credential/tooling/environment reason.

**Guardrails:** No secrets in logs or screenshots.

### 8.3 Dead code and cleanup pass

**What:** Remove unused imports, unused exports, unlinked helper files, and dead config fields.

**Where:** All changed source files.

**Why:** Project rule: dead code is priority before completion.

**Acceptance criteria:** `cargo clippy -- -D warnings` passes; no unused modules/files.

**Guardrails:** Verify references before deleting any file.

**Verification:** `cargo clippy -- -D warnings`; `grep`/`find` for obsolete names if any renamed.

## Acceptance Criteria Mapping

| Acceptance criterion | Verification |
| --- | --- |
| LSP disabled by default; no spawn/no diagnostics block | Settings default test; lifecycle disabled test |
| Successful write/hash_edit can append diagnostics | Fake LSP edit injection tests |
| Missing/crashed/slow server never fails edit | Degradation tests for spawn failure, crash, timeout |
| `diagnostics_wait_ms=2000`, `idle_shutdown_minutes=10` defaults | Settings default tests |
| Respawn capped at 2/server/session | Manager respawn-cap test |
| Injected diagnostics max 20 and ~2KB | Formatting/cap tests |
| All output redacted; no raw stdout/stderr | Redaction tests; metadata assertions |
| `diagnostics` tool file + workspace summary | Tool tests |
| `references` bounded `path:line:column`; outside path rejected | Tool tests with cwd/root rejection |
| Session replay no new event type | Lifecycle/session test checks ToolResult content only |
| Filtered non-secret env | Transport spawn test inspecting fake server env |
| MCP unchanged | Existing `cargo test --quiet mcp`; no MCP transport edits |
| Docs updated | Grep docs and manual review |
| Full repo health | `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings` |

## Risk Mitigations

### Cold-start latency

- Lazy-spawn only after first matching edit when enabled.
- `diagnostics_wait_ms` is total edit LSP budget, including cold spawn/initialize/sync/wait.
- No diagnostics block when server does not answer before deadline.
- Keep server warm for session; idle shutdown default 10 minutes; ToolRuntime drop shuts down all children.
- Tests include delayed diagnostics to prove no edit failure.

### Stale diagnostics

- Track `DocumentVersion` per file.
- Injection requires publishDiagnostics version >= synced version when server provides version.
- If server omits version, accept only diagnostics received after sync start and before deadline for that URI.
- Latest-wins store; stale version ignored.
- Tests include stale diagnostic notification.

### Token bloat

- Injection omits info/hints by default.
- Sort errors/warnings; cap at 20 entries and ~2KB.
- References and diagnostics tools have independent limits and truncation counts.
- Redact before output; no raw JSON/server logs.

### Process leaks

- Transport owns child and kills process tree on drop using existing helper.
- Explicit shutdown/exit on idle and session end.
- Tests verify child cleanup where feasible.

### Safety boundary regression

- Query tools use existing path resolver.
- Server env is cleared plus minimal PATH; no provider auth env.
- LSP errors never change edit success.
- No MCP transport coupling.

## Dispatch Plan for Code-Writing Subagents

1. **Settings + skeleton:** Phase 1 only. Verify config tests + `cargo check`.
2. **Transport/client:** Phase 2 only. Verify LSP codec/client fake-server tests.
3. **Store/manager:** Phase 3 only. Verify manager, diagnostics, stale/cap tests.
4. **Runtime injection:** Phase 4 only. Verify edit lifecycle tests.
5. **Tools registration:** Phase 5 only. Verify tool schema/dispatch/path safety tests.
6. **Integration tests:** Phase 6 only. Verify fake server and degradation suite.
7. **Docs/final:** Phase 7 + 8. Verify docs grep and full commands.

Subagents must not branch into async runtime, MCP transport refactor, code actions, or default-on behavior.
