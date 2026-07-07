### Read Tool
**Tool Name**: `read`
**Tool Description**: Read up to 8 text resources. Accepts workspace file paths, direct `http://` / `https://` URLs, and internal schemes: `skill://<name>`, `session://<id>`, `issue://<number>`, `pr://<number>`.
**Tool Arguments**:
- `paths`: required, array of string, min: 1, max: 8. Each item may include selector suffix.
- `offset`: optional, integer, min: 1. Legacy line offset for file reads only when no selector suffix is present.
- `limit`: optional, integer, min: 1, max: 2000. Legacy line limit for file reads only when no selector suffix is present.

**Selector suffixes** apply after resource text is resolved and win over `offset`/`limit`:
- `:N`: line N only
- `:N-M`: inclusive line range N through M
- `:-M`: beginning through line M
- `:N+`: line N through EOF
- `:N+K`: K lines starting at N
- `:raw`: bypass read-level headings/formatting; resource safety limits still apply
- `:raw:N-M`: raw mode plus line range

`skill://` reads configured skill `SKILL.md` only. `session://` reads current MC_HOME session JSONL by validated id. `issue://` and `pr://` use bounded `gh` subprocess calls with numeric ids only. URL reads reuse `web_fetch` SSRF guards, redaction, byte caps, and current extraction behavior; `:raw` does not bypass those URL protections.
