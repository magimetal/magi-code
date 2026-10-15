---
version: alpha
name: magi-code website
description: A dark, readable developer-tool showcase with Catppuccin Mocha accents and source-backed terminal examples.
colors:
  primary: "#cba6f7"
  primary-bright: "#e5cfff"
  on-primary: "#17111f"
  background: "#11111b"
  surface: "#181821"
  surface-hover: "#232230"
  border: "#32313f"
  text: "#e8e6ee"
  muted: "#b3b0c2"
  subtle: "#9895ac"
  success: "#a6e3a1"
  cyan: "#89dceb"
  button-secondary: "#1c1924bd"
  terminal-panel: "#1e1e2e"
  terminal-header: "#313244"
  terminal-text: "#cdd6f4"
  terminal-muted: "#a6adc8"
  terminal-dim: "#7f849c"
  terminal-border: "#585b70"
  terminal-tool: "#74c7ec"
  terminal-removed: "#f38ba8"
  terminal-changed: "#f9e2af"
  terminal-function: "#89b4fa"
  terminal-line-number: "#6c7086"
typography:
  headline-display:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 6.5rem
    fontWeight: 600
    lineHeight: 1.04
    letterSpacing: -0.065em
  headline-section:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 3.625rem
    fontWeight: 500
    lineHeight: 1.12
    letterSpacing: -0.045em
  headline-card:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 1.625rem
    fontWeight: 500
    lineHeight: 1.3
    letterSpacing: -0.025em
  body-hero:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 1.25rem
    fontWeight: 400
    lineHeight: 1.8
  body:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 1.125rem
    fontWeight: 400
    lineHeight: 1.65
  body-small:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 0.9375rem
    fontWeight: 400
    lineHeight: 1.65
  navigation:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 1.0625rem
    fontWeight: 400
    lineHeight: 1.65
  button:
    fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
    fontSize: 1.0625rem
    fontWeight: 600
    lineHeight: 1.65
  label-caps:
    fontFamily: 'ui-monospace, "SFMono-Regular", Consolas, "Liberation Mono", Menlo, monospace'
    fontSize: 0.875rem
    fontWeight: 400
    lineHeight: 1.6
    letterSpacing: 1.5px
  terminal-example:
    fontFamily: '"Magi Terminal", Menlo, Consolas, monospace'
    fontSize: 0.9375rem
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: 0px
rounded:
  none: 0px
  focus: 3px
  prompt: 4px
  source-link: 6px
  button: 7px
  panel: 8px
  card: 12px
spacing:
  micro: 4px
  xs: 8px
  sm: 12px
  md: 16px
  card-gap: 24px
  card-padding: 32px
  gutter-desktop: 48px
  section-mobile: 64px
  section-desktop: 104px
components:
  page:
    backgroundColor: "{colors.background}"
    textColor: "{colors.text}"
    typography: "{typography.body}"
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
  button-primary-hover:
    backgroundColor: "{colors.primary-bright}"
    textColor: "{colors.on-primary}"
  button-secondary:
    backgroundColor: "{colors.button-secondary}"
    textColor: "{colors.text}"
    typography: "{typography.button}"
    rounded: "{rounded.button}"
  showcase-card:
    rounded: "{rounded.card}"
    padding: "{spacing.card-padding}"
  install-panel:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    rounded: "{rounded.panel}"
  terminal-pane:
    backgroundColor: "{colors.background}"
    textColor: "{colors.terminal-text}"
    typography: "{typography.terminal-example}"
    rounded: "{rounded.none}"
  terminal-card-header:
    backgroundColor: "{colors.terminal-header}"
    textColor: "{colors.primary}"
    rounded: "{rounded.none}"
  terminal-card-body:
    backgroundColor: "{colors.terminal-panel}"
    textColor: "{colors.terminal-tool}"
    typography: "{typography.terminal-example}"
    rounded: "{rounded.none}"
---

# magi-code website design system

## Overview

The site introduces a terminal coding harness to developers. It pairs spacious, readable product copy with dense, recognizable terminal examples. Dark neutral surfaces, lavender accents, a Unicode logo, and a page-wide spiral galaxy establish the identity. The terminal is the centerpiece; decoration stays behind it.

This document follows the [DESIGN.md format](https://github.com/google-labs-code/design.md/blob/main/docs/spec.md) approximately. Tokens describe the current design, not a new theme. Headline token sizes are desktop caps; fluid sizing and responsive exceptions are specified below.

Implementation references: `styles.css` for the website, `mission-control.css` for the welcome replica, `tui-examples.css` for feature excerpts, and `landing.js` for optional motion and copying. `README.md` contains the TUI renderer map and verification limits. Keep this document and those styles in sync; no token-generation pipeline is required.

## Colors

Lavender `primary` maps to the site's `--accent`. Use it for primary actions, links, chapter numbers, and selected headline phrases. `primary-bright` is the hover/highlight counterpart. Green and cyan support status and technical details rather than competing with the main action.

Website surfaces are nearly neutral: `background` behind the page, `surface` for panels, and `surface-hover` for hover states. Use `text` for headings and primary content, `muted` for descriptions, and `subtle` for supporting notes. Thin `border` rules separate groups without bright outlines around everything.

`theme.js` adjusts website text colors toward black or white until they reach 4.6:1 against the theme's background, panel, code, and highlight surfaces. Terminal replicas retain the original palette through scoped `--source-*` colors. Translucent layers still need rendered contrast checks.

The hero's second headline line uses `linear-gradient(110deg, #e7d0ff, #cba6f7 45%, #91b7f1)`. Other color washes are low-opacity lavender, cyan, or green against dark surfaces. Avoid broad saturated backgrounds.

Terminal examples have a separate palette. Their body/header bands, text, dim metadata, and borders follow the actual Mocha renderer rather than website card colors. Success is green, changes are yellow, removals are pink-red, and tool text is sapphire. Preserve the renderer's semantic differences: a completed subagent chip is lavender, while a successful tool status glyph is green.

Default terminal timestamps and line-number gutters have known low-contrast combinations. The CSS-only **Higher-contrast examples** control and `prefers-contrast: more` lift those roles to `#a6adc8`. Do not claim the unmodified source palette meets web contrast requirements. Forced colors use system rendering and explicit selection colors.

## Typography

Use the system sans stack for headlines, navigation, descriptions, and controls. Reserve system monospace for the wordmark, code, eyebrows, and technical labels. The terminal uses locally hosted JetBrains Mono under the CSS family `Magi Terminal`, with regular and bold weights. Keep its bundled font license.

- Body copy is 18px at the default browser font size; hero copy is 20px. Navigation and buttons are 17px. Supporting copy is generally 14–15px.
- Main headline: `clamp(3.5rem, 7.3vw, 6.5rem)`, with `1.08` line-height and `-.05em` tracking. At 850px and below use `clamp(3.3rem, 9vw, 5.5rem)`; at 540px use `clamp(2.5rem, 12vw, 3.2rem)` so the revised headline fits narrow screens.
- Section headings: `clamp(2.25rem, 4vw, 3.625rem)`, with `1.16` line-height and `-.035em` tracking. Card headings are normally `1.625rem` with `-.015em` tracking. Body text stays uncompressed.
- Website headings use balanced wrapping, with 18ch section/intro and 26ch card heading limits. Short emphasized phrases stay together when they fit and wrap when necessary. Only the hero and installation headings retain deliberate HTML line breaks; other copy reflows naturally.
- Hero, section introductions, and installation copy use balanced lines; longer prose uses `text-wrap: pretty` to reduce orphan words. Browsers without these CSS features use normal wrapping. Inline code stays together when it fits and can wrap within narrower containers. These rules do not change terminal examples.
- Eyebrows use uppercase monospace with 1.5px tracking. The hero kicker uses 2px tracking before its mobile adjustments. Do not apply uppercase styling to paragraphs.
- Feature TUI excerpts use `0.9375rem / 1.4`, preserved whitespace, no ligatures, and no synthesized font styles.
- The welcome replica uses `calc(clamp(1rem, 1.22cqw, 1.125rem) - 1pt)`, with a readable floor near 14.67px at default settings. Only its decorative 75-column logo scales to fit the container.

Respect browser font preferences. Do not shrink terminal content to recover a screenshot's aspect ratio. JetBrains Mono is a visual approximation of the reference terminal font, not a confirmed identification.

## Layout

The homepage is a scrolling showcase with a centered hero, welcome screen, chapter anchors, feature examples, tools and integrations, providers, FAQ, installation, and footer. `/features/` is a practical guide with a feature directory and stable section anchors. `/docs/` is a generated technical reference with categorized index, article sidebar, local table of contents, and adjacent-page navigation. Keep real product evidence close to its explanatory copy.

The main container is `min(1320px, calc(100% - 96px))`. Side gutters step from 48px to 32px at 1100px, 20px at 850px, and 16px at 380px. These are viewport breakpoints, not device categories.

Homepage feature sections use two-column compositions, occasional three-column groups, and a full-width diff example. The feature guide uses a three-column directory and content cards, then stacks at narrower widths. Typical card gaps are 24px; card copy starts at 32px padding and reduces through 26px, 24px, and 20px. Spacing follows recurring 8px-based values with deliberate optical exceptions, not a strict mathematical scale.
Documentation uses a three-column desktop reading layout: categorized navigation, article, and on-page contents. It drops on-page contents below 1180px and replaces the sidebar with a native `<details>` navigation below 850px. Wide tables and code blocks scroll independently instead of widening the page.

Section introductions use a 1.4:1 heading/description grid, with description widths capped at 26rem. At 850px they stack, with descriptions capped at 38rem.

Chapter links use three columns on wide screens and two columns at 850px and below. At that breakpoint, major grids stack and navigation wraps visibly onto another row. At 540px, hero actions stack and installation code can scroll independently. Do not replace navigation with a JavaScript-dependent menu.

Two terminal layout rules coexist:

- The welcome replica reflows at container widths of 68rem and 40rem. Side panes move below the welcome, then stack; text and tabs wrap without removing content.
- Feature excerpts retain their column geometry inside focusable horizontal scroll containers. The diff remains Files / Original / Diff at 20% / 40% / 40%, with a 130ch minimum excerpt width. Scrolling is a website accommodation, not a claim that the application stacks those panes.

Check page-wide overflow from 320px through wide desktop and with 200% text enlargement. Inner code/example scrolling is intentional; page-wide horizontal scrolling is not.

## Elevation & Depth

Use surface changes, thin borders, and low-opacity gradients before shadows. Standard showcase cards use `linear-gradient(145deg, #211c2c, #181821 65%)`; a few feature groups have muted cyan/green washes to break up the long page.

The page sits over a fixed WebGL2 spiral galaxy tinted from theme accents, with a light vignette for text contrast. Hero intro, section headings, install copy, and FAQ heading sit on a soft, edgeless blurred backing (`--background` at 60%); the gradient headline adds a `drop-shadow` filter because `background-clip: text` rules out `text-shadow`. Light themes drop the galaxy's dust haze and keep only stars. The hero adds a faint grid and orbital ellipses. Showcase and Jev cards are translucent with background blur so the galaxy reads through them. Its terminal wrapper uses a diffuse lavender glow and dark lower shadow. The primary button uses a subtle `0 0 32px #cba6f717` glow, increasing on hover. Avoid heavy floating-card shadows throughout the rest of the page.

Motion is optional: 180ms button transitions, 650ms section entrances, a slow 16-second hero orbit, and a 32-second agent orbit. The galaxy camera eases through five scroll stages: tilted hero shot, dive along an arm, top-down diff view, subagent clusters orbiting the core, and a pulled-back install view with a brighter core. Section entrances send a pulse ring through the disk; fine pointers tilt the camera slightly. The logo shimmer changes colors in seven 83ms steps without moving glyphs.

**Pause motion** freezes ongoing decoration and suppresses entrances. Reduced-motion and forced-colors preferences produce static rendering. Content must remain visible before JavaScript runs or if it fails.

## Shapes

Website cards are softly rounded (12px), installation panels and outer terminal framing use 8px, source links use 6px, and main buttons use 7px. Status dots and decorative orbits are circular. Use 1px borders and the existing 2px lavender keyboard-focus outline with a 5px offset.

Do not apply website rounding inside TUI excerpts. Transcript cards are flat, borderless bands; ordinary panes and comment modals have square borders with titles sitting in the border line. The subagent feed alone has small rounded terminal corners. The welcome prompt uses one continuous 4px-radius frame. Preserve these distinctions instead of forcing every surface into one card style.

## Components

### Navigation and actions

The header places the monospace brand on the left, primary navigation centrally, and a bordered GitHub link on the right. The current-page marker is a short underline. Keep links visible and give navigation/secondary actions a minimum 44px target height.

Primary buttons use lavender with dark text; secondary buttons use a translucent dark fill and muted border. Main actions have a 54px minimum height and 24px horizontal padding. Hover brightens the primary fill or the secondary border. Keep focus visible and labels descriptive.

### Feature cards and diagrams

Use a small eyebrow, a short heading, explanatory copy, a relevant example, then a documentation link. Borders and padding group the content; do not turn every sentence into a nested card. Agent topology, command maps, and directory structures are conceptual diagrams and must be labeled separately from app screens.

### Terminal examples

Keep the welcome logo, rabbit, panels, prompt, and shortcuts as selectable HTML text. Do not render them with images, SVG, or canvas. The reference PNG is social/reference material only; the decorative hero canvas is outside the terminal.

Feature examples use synthetic content and real renderer structure. Put captions and website controls outside the mock:

- Read and Hash Edit: flat header/body bands, left status glyph, right timestamp, and padded body rows. Read shows a target and line count, not parameter JSON or a source preview.
- Activity Tree: prominent, always-visible selection/detail walkthrough. Square tree pane with timestamp/disclosure/status/label rows and a selected row; separate Selected Activity Detail modal with Status, tool identity, expanded Metadata / Params, and Sanitized Output. Label the two excerpts as sequential states, not simultaneous panes. Keep interaction instructions outside the mock.
- Session files: Unicode branches and `R W E` suffixes. Whole-row colors follow edit, then write, then read precedence.
- Subagents: settled/RUN batch header, task chips, selected task intent, an inset feed, and right-aligned `[View Subagent ↗]` text.
- Summary: pane title, Start/Stop state, numbered/latest entry heading, and plain summary text.
- Diff: three panes, old/new gutters, added/removed lines, underlined selection, and `[•]` comment markers. Comments use a centered square modal with black surround and border shortcuts, not avatar bubbles.

Mock actions remain noninteractive. Browser font rasterization, DIM rendering, and CSS strokes are approximations; do not present these as pixel-identical runtime captures.

### FAQ, installation, and preferences

FAQ uses native `<details>` with divider rows and plus/minus indicators. Installation uses a bordered code panel with a compact header, readable command block, and keyboard scrolling where needed. Reveal the copy button only when the secure Clipboard API is available; announce success or a manual-copy fallback in its status region.

Documentation code blocks reserve space above the code for a 44px copy button. A status message announces success or explains manual copying after failure. Closing a hero preview panel returns keyboard focus to its header toggle. Changes panes support keyboard scrolling.

Motion and contrast preferences are labeled native checkboxes outside the terminal. They work without JavaScript. Do not hide essential content or instructions behind optional effects.

## Do's and Don'ts

- Do preserve the difference between spacious website layout and cell-based terminal excerpts.
- Do use local assets and fonts. Keep the page usable without scripts and free of runtime third-party rendering requests.
- Do keep body copy readable, keyboard focus obvious, and wide examples independently scrollable.
- Do check TUI labels, colors, and structures against the renderer map in `README.md` before adding examples.
- Do label synthetic examples and conceptual graphics honestly.
- Don't replace the Unicode welcome screen with an image or reduce its type to fit a fixed aspect ratio.
- Don't invent TUI badges, rounded cards, or interaction patterns to make an example look more fashionable.
- Don't add constant motion to terminal content, hide content before reveal animations, or bypass motion preferences.
- Don't treat dim source-palette text as an accessibility guarantee; preserve the explicit higher-contrast alternative.
- Don't turn this document into a build dependency. Maintain the plain HTML/CSS/optional-JavaScript implementation and update these tokens when its design changes.
