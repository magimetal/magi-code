# Website verification observations

Historical observations copied from the website maintenance guide during documentation review. These describe prior checks, not verification of the current tree.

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
