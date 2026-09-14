# magi-code.app

A static feature showcase for magi-code. Plain HTML and CSS, with optional local JavaScript for decorative motion and clipboard copying. No framework, package dependencies, or build step.

## Preview

From the repository root:

```sh
python3 -m http.server 4173 --bind 127.0.0.1 --directory site
```

Open <http://localhost:4173>. Serve `site/` as the web root; root-relative asset URLs are intentional.

## Cloudflare Pages

Connect this repository to a Pages project with:

| Setting | Value |
| --- | --- |
| Framework preset | None |
| Root directory | Leave empty (repository root) |
| Build command | `exit 0` |
| Build output directory | `site` |

After deployment, add `magi-code.app` under the project's **Custom domains** and follow Cloudflare's DNS instructions. Deployment, DNS, and account changes are not performed by this repository.

`_headers` supplies the Content Security Policy, security headers, and image caching. The policy permits same-origin scripts, styles, fonts, and images; it does not allow inline scripts or remote services. `404.html` supplies a real not-found page instead of Pages' implicit SPA fallback. Python's preview server does not apply Pages headers or its custom 404 handling; verify those on the Pages preview deployment.

## Current scope

- `index.html`: hero, HTML Mission Control replica, four feature chapters, tools/integrations, providers/search, FAQ, and installation. Demos are explicitly illustrative, not live product output; tool cards and FAQ use native `<details>`.
- `styles.css`: neutral dark surfaces and Catppuccin Mocha accents; responsive navigation stays visible without a JavaScript menu. Body copy is 18–20px, navigation is 17px, and supporting labels are 14–15px at the default browser font size. Sizes use `rem` so browser font preferences are respected.
- `landing.js`: optional Canvas2D orbital field behind the hero, one-shot section entrances, and install-command copying. This canvas is decorative and outside the HTML terminal. No WebGL, Three.js, external scripts, or network API calls are used.
- `mission-control.css`: the static HTML/CSS welcome-screen replica. The Unicode logo, rabbit, shortcuts, panels, tabs, prompt, and status text are real DOM content, with no image, canvas, SVG, or JavaScript rendering. Body text uses the responsive scale minus 1pt, with a `calc(1rem - 1pt)` floor (about 14.67px by default); only the decorative 96-column logo scales with its container.
- `assets/jetbrains-mono-*.woff2`: locally hosted, unmodified JetBrains Mono regular and bold fonts from [JetBrains/JetBrainsMono](https://github.com/JetBrains/JetBrainsMono/tree/master/fonts/webfonts), distributed under the included `assets/jetbrains-mono-OFL.txt`. Glyph height and width are calibrated separately for the seamless block logo.
- `assets/mission-control-mocha.png`: original reference and social-preview image only. It is not displayed or fetched by the homepage. EXIF/text metadata is stripped; image data and color profiles are preserved.
- `assets/favicon.svg`: a compact M mark.
- `robots.txt`, `sitemap.xml`: production-domain discovery metadata.

**Features** currently links to the homepage overview. **Documentation** and feature guide links open the existing GitHub docs. Dedicated `/features/`, individual feature pages, and `/docs/` are future work; don't link to those routes until they exist.

The replica retains the reference's historical version/provider text; it is not a statement about the latest release or model availability. Product behavior and installation requirements come from the repository README and feature docs. The install command uses Cargo's latest published release rather than pinning the website to the repository's development version.

The initial screenshot hero was replaced after the user clarified that every part of the terminal should be HTML. The source artwork and sampled Mocha colors are verified; JetBrains Mono is a self-hosted visual match, not a confirmed identification of the original terminal font. Browser font rasterization can differ from Ghostty. The terminal's mock controls remain non-interactive; the new page demos and motion/clipboard controls are separate.

Following readability feedback, the screenshot's fixed aspect ratio is no longer enforced. Desktop retains the main pane, two side panels, vertical tabs, and prompt chrome at larger type sizes. Below a 68rem terminal width the side panels move below the welcome; below 40rem they stack, the tab labels become horizontal, and command descriptions/status text wrap. No panels or copy are hidden to make them fit. On narrow phones, the installation code block scrolls independently and is keyboard-focusable.

## Progressive enhancement and motion

Content is visible before JavaScript runs. Navigation, installation text, FAQ, and expandable tool examples work with scripts disabled or blocked. The copy button appears only when a secure Clipboard API is available, copies only `cargo install magi-code --locked`, and announces success or a manual-selection fallback in a status region.

The **Pause motion** checkbox below the terminal freezes the canvas, logo shimmer, and decorative CSS orbits, and suppresses section entrances. CSS effects obey it even without JavaScript. Reduced-motion and forced-colors preferences produce a static page and hide the unneeded pause control.

The canvas projects at most 72 particles with spatially bounded connections, caps device pixel ratio at 1.5, and schedules no more than 30 frames per second. It stops while offscreen or the document is hidden and preserves its scene when paused. Canvas2D or IntersectionObserver unavailability omits the field; static styling and the rest of the page remain usable.

The logo's CSS-only shimmer shifts its seven-column lavender palette left in 83ms steps, matching `fast_mode_rainbow_spans` in `src/tui/render/prompt.rs` and the timer in `src/tui/controller/pacing.rs`. Both parts of the Unicode logo share one animation; text and layout stay fixed. No analytics, remote fonts, cookies, or third-party requests are needed to render the site.

## Product-copy boundaries

Use `docs/features/` as the claim source, not illustrative screenshots:

- **Prompt size:** `prompt-construction.md`. The assembled prompt grows with repository instructions, skills, and profiles. Native tool schemas are separate; `/system-prompt` is not a total-request token measurement. No universal sub-1,000-token or comparative efficiency claim is established.
- **Search/providers:** `tools-and-safety.md` and `provider-authentication.md`. Active Codex search uses its backend; other providers use Exa with `EXA_API_KEY`. Direct public URL opening needs no search key. Explicit shell `curl` is a distinct path, not an automatic fallback. Codex access depends on account eligibility; quota displays are not exact billing.
- **Visibility/review:** `mission-control-tui.md`, `session-summarizer.md`, and `diff-review.md`. Tool displays are captured and bounded. Session files reflect dedicated file tools, not every shell/filesystem operation. `#diff-changes` sends unresolved review feedback, not automatically the changed code.
- **Agents/context:** `parallel-subagents.md`, `side-agent.md`, and `sessions-context-cache.md`. Summary observation is optional, off by default, and makes additional provider calls without tools. Side conversations share the working directory. Compaction is bounded; rewind is not a worktree backup and file restore covers captured `write`/`hash_edit` changes.
- **Local storage/integrations:** `configuration.md`. Runtime files default to `~/.magi-code`, with an absolute `MC_HOME` override and working-directory project settings. Provider inference still sends selected content. Herdr reporting is opt-in pane-state reporting, not native session restoration.

## Verification

```sh
node --check site/landing.js
git diff --check
```

Exercise the homepage at desktop and narrow mobile widths, keyboard-tab through navigation and calls to action, and follow the section anchors. Check that terminal body text never shrinks below `calc(1rem - 1pt)`, all panel text remains visible, and text enlargement reflows the layout. The terminal must contain selectable text, no image/canvas/SVG elements or focusable mock controls, and no reference-PNG network request. The installation code block may scroll independently and must be keyboard-scrollable. Keep the welcome screen faithful without restoring unreadable scaled typography.

Expansion checks observed in headless Chromium 145:

- No page-wide horizontal overflow at 320, 390, 768, 1024, 1200, 1440, and 1920px, at both default and 200% root font size. Desktop/mobile screenshots reviewed, including enlarged mobile agent cards.
- Keyboard skip link, chapter anchors, FAQ/tool expansion, installation-code scrolling, and pause/resume worked. Clipboard success and denied-copy fallback worked.
- Canvas movement, frozen pause/resume, offscreen suspension, simulated document-hidden suspension, reduced motion, and forced colors checked. Disabled JavaScript, blocked script, unavailable canvas/observers, and unavailable clipboard preserved content and native controls.
- No runtime errors, CSP violations, external render requests, or reference-PNG requests with a local server applying `_headers` to responses.
- Axe reported no automatic violations at 320/1440px with details expanded or on the 404 document. Contrast remains a manual-review area: gradients, pseudo-elements, and decorative glyphs are inconclusive to Axe. Checked core text/button palettes have at least 4.96:1 contrast against the conservative dark-surface sample; this is not an accessibility certification.
- The 404 document reflowed and its return-home link worked. Actual Pages header/routing behavior, deployment/DNS, Safari/Firefox, physical-terminal font matching, screen-reader announcements, and native browser zoom remain unverified. Root-font enlargement is not a browser-zoom test.

There are no committed site test dependencies or build commands. Rust checks do not exercise this website.
