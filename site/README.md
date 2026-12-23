# magi-code.app

Static website with local CSS and JavaScript. No framework, package dependencies, analytics, remote fonts, or deployment build step.

## Preview and generate

From repository root:

```sh
python3 scripts/build_site_docs.py
python3 -m http.server 4173 --bind 127.0.0.1 --directory site
```

Open <http://localhost:4173>. Serve `site/` as the web root; asset URLs are root-relative. Edit technical references in `docs/features/`, not generated `site/docs/` pages. Commit regenerated output and `sitemap.xml`. Add new references to the generator's category map; unassigned pages stop generation.

## Deployment

Cloudflare Pages project `magi-code-app` serves <https://magi-code.app> from `magimetal/magi-code`:

| Setting | Value |
| --- | --- |
| Production branch | `main` |
| Framework preset | None |
| Root directory | Repository root |
| Build command | `exit 0` |
| Build output | `site` |
| Build watch paths | `site/*` |
| Preview deployments | Disabled |

Push generated `site/` changes to `main` to deploy. The custom domain uses a proxied CNAME to `magi-code-app.pages.dev`; manage DNS and deployment settings in Cloudflare.

`_headers` supplies CSP, security headers, and image caching. Scripts, styles, fonts, and images must stay local; inline scripts and remote services are not allowed. `404.html` prevents the implicit SPA fallback. Python's preview server does not apply these headers or custom error routing; verify them separately on Pages.

## File ownership

| Files | Purpose |
| --- | --- |
| `index.html`, `styles.css` | Homepage, feature chapters, FAQ, shared responsive layout |
| `features/index.html` | Practical feature workflows and links to exact contracts |
| `docs/`, `docs.css`, `docs.js` | Generated references, navigation, filtering, highlighting, copy controls |
| `theme.js` | Shared theme selection and local persistence |
| `landing.js` | Galaxy, entrances, install copying, synthetic hero session |
| `mission-control.css`, `tui-examples.css` | HTML terminal replica and labeled feature excerpts |
| `assets/jetbrains-mono-*.woff2` | Bundled JetBrains Mono fonts; retain `jetbrains-mono-OFL.txt` |
| `assets/mission-control-activity.png` | Social image, scaled from `docs/images/activity-details.png`; never load it as the hero |
| `robots.txt`, `sitemap.xml` | Production-domain discovery |

## Terminal examples

Examples use synthetic content, not captured sessions. The hero is selectable DOM text. Its version and model labels are illustrative, not availability claims. Only hero header toggles, Pin, panel close controls, rail tabs, and Changes file rows are interactive. Other mock controls stay static.

Match current source rather than old screenshots:

| Example | Source |
| --- | --- |
| Tool and Code Mode cards | Meaning: `src/output/tool_card.rs`, `src/output/tool_card/` (adapters, `code_mode.rs`, `bash_notices.rs`); rendering: `src/tui/transcript_cards/visual_lines.rs`, `src/tui/transcript_cards/visual_lines/`, `src/tui/transcript_cards/projection/tool_adapters.rs` |
| Welcome screen | `src/tui/render/transcript/welcome.rs` |
| Activity and detail | `src/tui/render/activity.rs`, `src/tui/activity.rs`, `src/tui/modal_container.rs` |
| Session Files and Summary | `src/tui/render.rs`, `src/tui/state/session_files.rs`, `src/tui/state/summary.rs` |
| Diff and comments | `src/tui/diff/render.rs`, `src/tui/modal_container.rs` |
| Header and panel layout | `src/tui/render/header.rs`, `src/tui/layout.rs`, `src/tui/render/modals.rs` |

Activity selection and detail show sequential states together. Metadata starts collapsed in the app; the excerpt shows it expanded. Conceptual diagrams and explanatory cards are not UI replicas. Browser fonts, dim text, and strokes approximate terminal output; never change Rust rendering to fit the website.

Readability takes priority over screenshot proportions. Keep terminal body text at least `calc(1rem - 1pt)`. Reflow narrow panels and status text; let fixed-column excerpts scroll in keyboard-focusable containers. Higher-contrast examples and `prefers-contrast: more` lift dim roles without claiming the source palette meets web contrast requirements.

## Copy and behavior boundaries

Use current feature references for claims. In particular:

- Code Mode is enabled by default, keeps normal tool protections, and cannot roll back completed actions. Card footers estimate tokens sent and returned (`≈N out · ≈M in`), not billed usage. Every tool card shows the agent's intent.
- Subagents are disabled by default for direct calls and Code Mode independently. Present delegation as an option for user-directed tasks, not the main workflow. `/subagents` manages profiles; tool availability belongs in `/settings`.
- Session Files is not a filesystem audit. Optional Bash entries are inferred, not confirmed mutations.
- `#diff-changes` sends unresolved review comments and anchors, not a full diff. Rewind restores only captured file-tool changes.
- Local storage does not mean offline inference. Providers receive selected context; optional summaries, Progressive Session Maintenance (PSM), and Jev checks make additional requests.
- Background Bash jobs live only while their owning session runs; `/background-jobs` covers the primary conversation, not side conversations or subagents.
- Web search uses Codex's backend when active, otherwise Exa with its key. Public URL opening and explicit shell HTTP requests are separate paths.

Without JavaScript, navigation, copyable installation text, FAQ, Activity walkthrough, and contrast controls remain usable. Clipboard buttons appear only with secure Clipboard API support and must offer manual-selection feedback on denial. Pause motion freezes decorative effects and suppresses entrances. Reduced motion keeps a still view; forced colors hides the galaxy. Hidden tabs stop animation.

## Verification

```sh
python3 scripts/build_site_docs.py
python3 -m py_compile scripts/build_site_docs.py
node --check site/landing.js
node --check site/docs.js
node --check site/theme.js
git diff --check
```

Also inspect desktop and mobile, enlarged text, dark/light themes, keyboard navigation, filtering, scrollable code/tables, clipboard success/denial, pause/resume, reduced motion, forced colors, and disabled/failed JavaScript. Check browser errors and requests: no external rendering assets or reference-PNG request. Apply `_headers` separately to verify CSP and Pages routing. Rust compilation does not verify website behavior.

[Prior browser observations](../docs/archive/website-verification-observations.md) are historical, not current acceptance evidence. Automated accessibility scans do not replace manual contrast, keyboard, or screen-reader checks.
