# magi-code.app

A static feature showcase for magi-code. Plain HTML and CSS, with optional local JavaScript for decorative motion and clipboard copying. No framework, package dependencies, or build step.

## Preview

From the repository root:

```sh
python3 -m http.server 4173 --bind 127.0.0.1 --directory site
```

Open <http://localhost:4173>. Serve `site/` as the web root; root-relative asset URLs are intentional.

## Cloudflare Pages

Live at <https://magi-code.app>, hosted by the `magi-code-app` Pages project. Git integration uses these settings:

| Setting | Value |
| --- | --- |
| Repository | `magimetal/magi-code` |
| Production branch | `main` |
| Framework preset | None |
| Root directory | Leave empty (repository root) |
| Build command | `exit 0` |
| Build output directory | `site` |
| Build watch paths | `site/*` |
| Preview deployments | Disabled |

Push changes under `site/` to `main` to deploy automatically. Generate and commit documentation output before pushing changes to `docs/features/`. Pages serves <https://magi-code-app.pages.dev>; the custom domain uses a proxied CNAME from `magi-code.app` to `magi-code-app.pages.dev`, with HTTPS active. Manage project settings and DNS in Cloudflare.

`_headers` supplies the Content Security Policy, security headers, and image caching. The policy permits same-origin scripts, styles, fonts, and images; it does not allow inline scripts or remote services. `404.html` supplies a real not-found page instead of Pages' implicit SPA fallback. Python's preview server does not apply Pages headers or its custom 404 handling; verify those on the Pages preview deployment.

## Current scope

- `index.html`: hero, HTML Mission Control replica, six feature chapters (Code Mode first, then Visibility, Agents, Sessions, Customization, Jev), tools/integrations, providers/search, FAQ, and installation. Activity Tree leads Visibility with an always-visible selection/detail walkthrough and a direct hero link. Feature excerpts are labeled static/synthetic; only FAQ uses native `<details>`.
- `features/index.html`: a dedicated, self-contained practical guide for Mission Control, providers, tools, sessions, review, customization, delegation, integrations, appearance, configuration, and troubleshooting. Each section covers use, configuration, examples, important boundaries, and a path to exact technical contracts.
- `docs/`: generated, committed technical documentation pages sourced from `docs/features/**/*.md`. `scripts/build_site_docs.py` owns rendering, navigation, metadata, cross-links, and sitemap entries. `docs.css` owns documentation layout; `docs.js` progressively enhances index filtering.
- `styles.css`: shared semantic color roles and responsive layout. `theme.js` applies every built-in magi-code theme plus Matrix Green, saves selection locally, and keeps that selection across homepage, feature guide, documentation, and 404 routes.
- `landing.js`: optional page-wide WebGL2 galaxy with scroll-driven camera, one-shot section entrances, install-command copying, and hero session simulation. Galaxy follows selected theme and remains outside HTML terminal. No Three.js, external scripts, or network API calls.
- `mission-control.css`: HTML/CSS Mission Control replica: three-row header (session + `[Alt+1-3]` panel toggles + `[Alt-A] Pin`, branch + `[Shift-Tab] Cycle Tabs`, rule), bordered Transcript, stacked header panels (Activity Tree, Session Files, Summary), and a 5-column Transcript/Changes rail. Starts pinned with Activity Tree and Session Files open. Theme selector above replica changes whole site and all terminal examples; replica content is DOM text with no image or canvas rendering. With JavaScript, header toggles, Pin, panel `Hide [X]` controls, and rail tabs become buttons: toggles stack panels in opening order, Pin narrows Transcript (pinning with none open opens all three; unpinning closes them), and pinned panels hide on Changes. `landing.js` plays a synthetic session once: prompt typing, transcript cards, Activity Tree rows, Session Files, status, and usage. Edits and writes populate a Changes view mirroring the TUI (Files / Original / Diff columns, whole-file rows); the Changes tab shows accent `●` until opened. The simulation runs only while the terminal is on screen, the tab is visible, motion is allowed, and Pause motion is off. Welcome content keeps its size so layout does not move. Body text uses responsive scale minus 1pt, with a `calc(1rem - 1pt)` floor; only decorative 75-column logo scales with container.
- `tui-examples.css`: source-backed tool, Code Mode, Bash file tracking, Activity, Session Files, subagent, Summary, and diff/comment excerpts. Excerpts follow selected theme. Wide excerpts preserve columns in keyboard-scrollable containers rather than shrinking or stacking TUI panes.
- `assets/jetbrains-mono-*.woff2`: locally hosted, unmodified JetBrains Mono regular and bold fonts from [JetBrains/JetBrainsMono](https://github.com/JetBrains/JetBrainsMono/tree/master/fonts/webfonts), distributed under the included `assets/jetbrains-mono-OFL.txt`. Glyph height and width are calibrated separately for the seamless block logo.
- `assets/mission-control-mocha.png`: original reference and social-preview image only. It is not displayed or fetched by the homepage. EXIF/text metadata is stripped; image data and color profiles are preserved.
- `assets/favicon.svg`: a compact M mark.
- `robots.txt`, `sitemap.xml`: production-domain discovery metadata.

**Features** links to `/features/`, a practical guide with section deep links. **Documentation** links to `/docs/`, a searchable static rendering of every published technical reference and release note. Run `python3 scripts/build_site_docs.py` after changing `docs/features/`; generated pages stay committed because Pages serves `site/` without a build step.

The replica shows `MAGI-CODE v0.91.0` and sample provider/model text; it is not a statement about model availability. Product behavior and installation requirements come from the repository README and feature docs. The install command uses Cargo's latest published release rather than pinning the website to the repository's development version.

The initial screenshot hero was replaced after the user clarified that every part of the terminal should be HTML. The source artwork and sampled Mocha colors are verified; JetBrains Mono is a self-hosted visual match, not a confirmed identification of the original terminal font. Browser font rasterization can differ from Ghostty. By user request, header toggles, Pin, panel close controls, rail tabs, and Changes file rows are interactive; other mock controls stay static.

Following readability feedback, the screenshot's fixed aspect ratio is no longer enforced. Desktop keeps the header, Transcript, pinned panels, vertical rail, and prompt chrome at larger type sizes. Below a 68rem terminal width the panels move below Transcript; below 40rem they stack, rail labels become horizontal, and command descriptions/status text wrap. No panels or copy are hidden to make them fit. On narrow phones, the installation code block scrolls independently and is keyboard-focusable.

## TUI example fidelity

Feature examples use synthetic paths, timestamps, tasks, source code, and summary text. They are hand-authored HTML excerpts checked against the current renderer, not captured runtime sessions or generated Ratatui buffers. Website captions, Activity walkthrough instructions, scroll containers, and contrast checkbox are outside the mock. Activity selection and detail are sequential states shown together, not simultaneous TUI panes; the shortened detail excerpt shows Metadata / Params expanded, although it starts collapsed in the app. Conceptual agent topology, command map, and default-directory diagram are explicitly distinguished from TUI screens. Side/context/provider cards are explanatory copy, not UI replicas.

| Excerpt | Renderer evidence | Visual contract |
| --- | --- | --- |
| Read / Hash Edit | `src/tui/transcript_cards/visual_lines.rs`, `projection/tool_adapters.rs`, `tests/read.rs`, `tests/hash_edit.rs` (last three under `src/tui/transcript_cards/`) | Flat header/body bands, status at left, timestamp at right, blank padded body rows. Read shows target and line count, not source or Params; Hash Edit includes its changed-line preview. |
| Code Mode | `src/tui/transcript_cards/projection/code_mode.rs`, `tests/code_mode.rs` (under `src/tui/transcript_cards/`) | `Code Mode • N calls` header (`● ` running, `✓`/`⚠`/`✗`/`⊘` settled, elapsed time when done); rounded Intent box; live `N calls completed` over rounded nested-call feed; completed cards show `Model response: ≈N tokens` (estimate, not billing), `tool ×N` counts, outcome line, and tracked changed paths. |
| Bash file tracking | `src/tui/transcript_cards/tests/bash.rs`, `src/tui/state/session_files.rs` | Rounded `Jev: file tracking · N files inferred · R / W / E · min confidence N%` row above Intent; outcomes such as `no files inferred`, `skipped (worker busy)`, `timed out`, or `local`. Session Files marks entries `(inferred)`. |
| Activity Tree / Selected Activity Detail | `src/tui/render/activity.rs`, `src/tui/activity.rs`, `src/tui/modal_container.rs` | Plain tree border, timestamp/disclosure/status/label rows, selected row. Click or Enter opens a separate square detail modal with border shortcuts, Status, tool identity, Metadata / Params, and Sanitized Output. Metadata starts collapsed; the synthetic excerpt shows it expanded. |
| Session Files | `src/tui/render.rs::draw_session_files`, `src/tui/state/session_files.rs` | Unicode branches, reason suffixes in R/W/E order, whole-row color with E > W > R precedence, `R read  W written  E edited` legend row; inferred Bash entries carry `(inferred)`. |
| Subagents | `src/tui/transcript_cards/visual_lines.rs::append_subagent_card_lines`, `tests/subagent_tail.rs` | Batch settled/RUN header without leading glyph, status chips with reversed selected chip, task intent, rounded inset feed, right-aligned `[View Subagent ↗]`. Completed chips use accent, not the tool-success green. |
| Summary | `src/tui/render.rs::draw_summary`, `src/tui/state/summary.rs` | Plain pane, `[ Stop ] Waiting · Enter`, numbered/latest entry heading, plain text; no timestamp. |
| Diff / comment | `src/tui/diff/render.rs`, `src/tui/modal_container.rs` | 20/40/40 Files/Original/Diff panes; line-number gutters, added/removed rows, `[•]` comment marker, underlined selection. Centered square comment editor with black surround and border shortcuts; no avatar or inline bubble. The prompt/rail are outside the excerpt. |

Colors follow `src/appearance.rs`, `src/tui/theme.rs`, and the locked Opaline Catppuccin Mocha palette. Browser font metrics, DIM rendering, CSS strokes, and cropped viewport dimensions remain approximations—not a pixel-identical physical-terminal capture. Do not change the Rust renderer to accommodate the website.

The source palette has low-contrast dim timestamps and line numbers. **Higher-contrast examples** provides CSS-only overrides for those roles; `prefers-contrast: more` requests the same overrides. This is an explicit website accommodation, not a claim that the source palette meets web contrast requirements. It leaves layouts and the welcome replica unchanged.

## Progressive enhancement and motion

Content is visible before JavaScript runs. Navigation, installation text, FAQ, the Activity selection/detail walkthrough, and preview contrast control work with scripts disabled or blocked. The copy button appears only when a secure Clipboard API is available, copies only `cargo install magi-code --locked`, and announces success or a manual-selection fallback in a status region.

The **Pause motion** checkbox below the terminal freezes the galaxy, logo shimmer, and decorative CSS orbits, and suppresses section entrances. CSS effects obey it even without JavaScript. Reduced-motion preference renders one still hero frame; forced colors hides the galaxy. Both hide the unneeded pause control.

The galaxy draws 48,000 stars (18,000 on narrow or touch screens) at display refresh rate, caps device pixel ratio at 2, and stops while the document is hidden. Sustained frames slower than ~42fps shed stars down to 8,000, then drop to 1× resolution. Without WebGL2 the canvas stays empty; static styling and the rest of the page remain usable.

The logo's CSS-only shimmer shifts its seven-column lavender palette left in 83ms steps, matching `fast_mode_rainbow_spans` in `src/tui/render/prompt.rs` and the timer in `src/tui/controller/pacing.rs`. Both parts of the Unicode logo share one animation; text and layout stay fixed. No analytics, remote fonts, cookies, or third-party requests are needed to render the site.

## Product-copy boundaries

Use `docs/features/` as the claim source, not illustrative screenshots:

- **Prompt size:** `prompt-construction.md`. The assembled prompt grows with repository instructions, skills, and profiles. Native tool schemas are separate; `/system-prompt` is not a total-request token measurement. No universal sub-1,000-token or comparative efficiency claim is established.
- **Search/providers:** `tools-and-safety.md` and `provider-authentication.md`. Active Codex search uses its backend; other providers use Exa with `EXA_API_KEY`. Direct public URL opening needs no search key. Explicit shell `curl` is a distinct path, not an automatic fallback. Codex access depends on account eligibility; quota displays are not exact billing.
- **Visibility/review:** `mission-control-tui.md`, `session-summarizer.md`, and `diff-review.md`. Tool displays are captured and bounded. Session Files reflect dedicated file tools plus, when enabled, inferred Bash activity; neither is a full filesystem audit, and inferred entries are never confirmed mutations. `#diff-changes` sends unresolved review feedback, not automatically the changed code.
- **Code Mode:** `code-mode.md`. Enabled by default unless explicitly disabled in settings; changes require restart. Nested calls use normal approvals, hooks, cancellation, and records; not a transaction. Card token counts are estimates, not billed usage.
- **Agents/context:** `parallel-subagents.md`, `side-agent.md`, and `sessions-context-cache.md`. Summary observation is optional, off by default, and makes additional provider calls without tools. Side conversations share the working directory. Compaction is bounded; rewind is not a worktree backup and file restore covers captured `write`/`hash_edit` changes.
- **Jev:** `jev-and-internal-tooling.md`. All Jev features are optional and disabled by default. Enabled assessments send bounded state to TypeSafe. Current features are Bash and prose protection, prompt injection protection, completion verification, Bash file tracking, and a local response cache. There is no Jev agent tool.
- **Local storage/integrations:** `configuration.md`. Runtime files default to `~/.magi-code`, with an absolute `MC_HOME` override and working-directory project settings. Provider inference still sends selected content. Herdr reporting is opt-in pane-state reporting, not native session restoration.

## Verification

```sh
python3 scripts/build_site_docs.py
python3 -m py_compile scripts/build_site_docs.py
node --check site/landing.js
node --check site/docs.js
git diff --check
```

Exercise the homepage at desktop and narrow mobile widths, keyboard-tab through navigation and calls to action, and follow the section anchors. Check that terminal body text never shrinks below `calc(1rem - 1pt)`, all panel text remains visible, and text enlargement reflows the layout. The terminal must contain selectable text, no image/canvas/SVG elements, no focusable mock controls other than the hero replica buttons listed below, and no reference-PNG network request. The installation code block may scroll independently and must be keyboard-scrollable. Keep the welcome screen faithful without restoring unreadable scaled typography.

Activity walkthrough checks with `dev-browser --headless` against the local preview:

- Tree and detail remain visible at 320, 390, 768, 1024, 1440, and 1920px, at default and 200% root font size, without page-wide horizontal overflow. Desktop, mobile, and forced-colors screenshots reviewed.
- Hero link works by keyboard; both Activity excerpt containers accept keyboard focus, show focus outlines, and scroll horizontally. Excerpt mock controls remain noninteractive; only the hero replica's header toggles, Pin, panel close controls, rail tabs, and Changes file rows are buttons.
- Contrast checkbox and `prefers-contrast: more` lift dim text; forced colors preserve the selected row. Reduced-motion rendering and script-disabled mobile content checked. No external resources or reference-PNG requests observed.
- `node --check site/landing.js` and `git diff --check` pass. No new automated accessibility scan, Pages deployment/header check, cross-browser test, or native browser-zoom test performed for this update.

Previous checks observed in headless Chromium 145 (before the always-visible Activity walkthrough replaced the disclosure):

- No page-wide horizontal overflow at 320, 390, 768, 1024, 1200, 1440, and 1920px, at both default and 200% root font size. Desktop/mobile screenshots reviewed, including enlarged mobile agent cards.
- Keyboard skip link, chapter anchors, FAQ/Activity disclosure, installation-code scrolling, and pause/resume worked. All six TUI excerpt containers are keyboard-scrollable at 320px; internal mock actions remain noninteractive. Clipboard success and denied-copy fallback worked.
- Canvas movement, frozen pause/resume, offscreen suspension, simulated document-hidden suspension, reduced motion, and forced colors checked. Disabled JavaScript, blocked script, unavailable canvas/observers, and unavailable clipboard preserved content and native controls.
- No runtime errors, CSP violations, external render requests, or reference-PNG requests with a local server applying `_headers` to responses.
- Axe reports source-palette contrast findings on dim timestamps and diff line numbers. With **Higher-contrast examples** enabled, no automatic violations were reported at 320/1440px with details expanded. The 404 document also had no automatic violations. Gradients, pseudo-elements, and decorative glyphs still require manual contrast review; this is not an accessibility certification.
- The 404 document reflowed and its return-home link worked. Actual Pages header/routing behavior, deployment/DNS, Safari/Firefox, physical-terminal font matching, screen-reader announcements, and native browser zoom remain unverified. Root-font enlargement is not a browser-zoom test.

There are no committed site test dependencies or package build. The standard-library documentation generator produces committed static output. Rust checks do not exercise this website.
