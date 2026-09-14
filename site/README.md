# magi-code.app

A static homepage for magi-code. Plain HTML and CSS, with no framework, JavaScript, package dependencies, or build step.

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

`_headers` supplies the Content Security Policy, security headers, and image caching. `404.html` supplies a real not-found page instead of Pages' implicit SPA fallback. Python's preview server does not apply Pages headers or its custom 404 handling; verify those on the Pages preview deployment.

## Current scope

- `index.html`: homepage, navbar, feature overview, and installation.
- `styles.css`: neutral dark surfaces and Catppuccin Mocha accents; responsive navigation stays visible without a JavaScript menu. Body copy is 18–20px, navigation is 17px, and supporting labels are 14–15px at the default browser font size. Sizes use `rem` so browser font preferences are respected.
- `mission-control.css`: the static HTML/CSS welcome-screen replica. The Unicode logo, rabbit, shortcuts, panels, tabs, prompt, and status text are real DOM content, with no image, canvas, SVG, or JavaScript rendering. Body text uses the responsive scale minus 1pt, with a `calc(1rem - 1pt)` floor (about 14.67px by default); only the decorative 96-column logo scales with its container.
- `assets/jetbrains-mono-*.woff2`: locally hosted, unmodified JetBrains Mono regular and bold fonts from [JetBrains/JetBrainsMono](https://github.com/JetBrains/JetBrainsMono/tree/master/fonts/webfonts), distributed under the included `assets/jetbrains-mono-OFL.txt`. Glyph height and width are calibrated separately for the seamless block logo.
- `assets/mission-control-mocha.png`: original reference and social-preview image only. It is not displayed or fetched by the homepage. EXIF/text metadata is stripped; image data and color profiles are preserved.
- `assets/favicon.svg`: a compact M mark.
- `robots.txt`, `sitemap.xml`: production-domain discovery metadata.

**Features** currently links to the homepage overview. **Documentation** and feature guide links open the existing GitHub docs. Dedicated `/features/`, individual feature pages, and `/docs/` are future work; don't link to those routes until they exist.

The replica retains the reference's historical version/provider text; it is not a statement about the latest release or model availability. Product behavior and installation requirements come from the repository README and feature docs. The install command uses Cargo's latest published release rather than pinning the website to the repository's development version.

The initial screenshot hero was replaced after the user clarified that every part of the terminal should be HTML. The source artwork and sampled Mocha colors are verified; JetBrains Mono is a self-hosted visual match, not a confirmed identification of the original terminal font. Browser font rasterization can differ from Ghostty. Keep controls static until interaction is explicitly requested.

Following readability feedback, the screenshot's fixed aspect ratio is no longer enforced. Desktop retains the main pane, two side panels, vertical tabs, and prompt chrome at larger type sizes. Below a 68rem terminal width the side panels move below the welcome; below 40rem they stack, the tab labels become horizontal, and command descriptions/status text wrap. No panels or copy are hidden to make them fit. On narrow phones, the installation code block scrolls independently and is keyboard-focusable.

## Verification

Exercise the homepage at desktop and narrow mobile widths, keyboard-tab through navigation and calls to action, and follow the section anchors. Check that terminal body text never shrinks below `calc(1rem - 1pt)`, all panel text remains visible, and browser text enlargement reflows the layout. The terminal must contain selectable text, no image/canvas/SVG elements or focusable mock controls, and no reference-PNG network request. Check for page-wide horizontal overflow; the installation code block may scroll independently. Compare the desktop terminal appearance with the reference without reinstating its unreadable scaled typography. Navigation and content must remain usable without JavaScript. Check `404.html` and security headers on a Pages preview before launch.

No analytics, remote font services, cookies, or third-party requests are needed to render the site. The logo's CSS-only shimmer shifts its seven-column lavender palette left in 83ms steps, matching `fast_mode_rainbow_spans` in `src/tui/render/prompt.rs` and the timer in `src/tui/controller/pacing.rs`. Both parts of the Unicode logo share one animation; text and layout stay fixed. The checkbox below the mock pauses/resumes it without JavaScript. Reduced-motion and forced-colors users receive a static logo with no pause control. Verify changing color phases, pause/resume, and both media preferences in the browser.
