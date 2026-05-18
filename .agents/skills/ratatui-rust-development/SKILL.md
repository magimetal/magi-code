---
name: ratatui-rust-development
description: Use this skill when developing, modifying, reviewing, debugging, testing, documenting, or architecting Rust terminal UI applications or widget libraries that use Ratatui. On-demand. NOT for unrelated Rust backend work unless it touches terminal UI integration.
---

```xml
<Ratatui-Rust-Development>
  <Overview>
    <Purpose>Guide implementation, debugging, review, testing, and documentation of Rust terminal UIs that use Ratatui with high execution accuracy and low ambiguity.</Purpose>
    <TechnicalIntent>Preserve terminal safety, explicit state transitions, idiomatic Rust architecture, responsive rendering, portability, accessibility, and user ergonomics.</TechnicalIntent>
    <MentalModel>Ratatui is an immediate-mode rendering layer, not an application framework. The application owns state, event handling, async work, routing, persistence, logging, and shutdown.</MentalModel>
  </Overview>
  <Trigger-Conditions>
    <Use-When>Use for new Ratatui app scaffolding; existing TUI changes; TUI architecture; raw mode, alternate screen, input, flicker, or layout debugging; custom/stateful widgets; async background work; snapshot tests; tui-rs migration; Ratatui code review.</Use-When>
    <Do-Not-Use-When>Do not use as the primary guide for unrelated Rust backend work unless the task touches terminal UI integration.</Do-Not-Use-When>
  </Trigger-Conditions>
  <Missing-Context-Gate>
    <Required-Context>Before code-level guidance, determine task class: new-app creation, modification, debugging, review, testing, migration, or documentation.</Required-Context>
    <Required-Context>When a repository is available, inspect target files plus Ratatui/Crossterm versions in Cargo.toml and Cargo.lock before selecting APIs, dependencies, templates, or migration steps.</Required-Context>
    <Blocked-Behavior>If the objective, target files, or version constraints are missing and materially affect the answer, STOP and ask exactly one targeted question before giving implementation guidance.</Blocked-Behavior>
    <NonBlocking-Behavior>If context is incomplete but not material, proceed with an explicit assumption and label version-sensitive advice.</NonBlocking-Behavior>
  </Missing-Context-Gate>
  <Priority-Order>
    <Item order="1">Correct terminal lifecycle and guaranteed cleanup.</Item>
    <Item order="2">Correct state transitions and event handling.</Item>
    <Item order="3">Architecture sized to actual complexity.</Item>
    <Item order="4">Readable, idiomatic Rust with narrow dependencies.</Item>
    <Item order="5">Responsive rendering and predictable performance.</Item>
    <Item order="6">Terminal portability, accessibility, and user ergonomics.</Item>
  </Priority-Order>
  <Guardrails>
    <Rule>Obey versions pinned in Cargo.toml and Cargo.lock; do not apply Ratatui 0.30 APIs to 0.26/0.27/0.28/0.29 projects without checking compatibility.</Rule>
    <Rule>Prefer non-destructive inspection and focused edits. Do not run cargo build, cargo test, cargo clippy, snapshot acceptance, or migration-wide rewrites unless the user asks or the execution context explicitly permits it.</Rule>
    <Rule>Never leave terminal cleanup implicit: raw mode, alternate screen, mouse capture, focus capture, panic/error restore, and log routing must have an owner and teardown path.</Rule>
    <Rule>Do not mix incompatible input APIs such as blocking crossterm event::read/poll with async EventStream in competing loops.</Rule>
    <Rule>Do not mutate business state from render code or worker tasks; route inputs/results through app actions, messages, or update functions.</Rule>
    <Rule>Do not print ANSI escape strings, println!, eprintln!, dbg!, or direct stdout output into an owned alternate-screen TUI.</Rule>
    <Rule>Do not add Tokio, component architecture, unbounded channels, mouse-only workflows, or broad migrations unless requirements justify the complexity.</Rule>
  </Guardrails>
  <Execution-Procedure>
    <Step order="1">Classify the task and collect only missing objective, target, and version context needed for a safe answer.</Step>
    <Step order="2">Inspect Cargo.toml/Cargo.lock and existing TUI architecture before recommending dependencies, APIs, templates, or migration steps.</Step>
    <Step order="3">Select the smallest viable architecture: tiny App loop, action/message update loop, TEA-style model/update/view, or component architecture for larger systems.</Step>
    <Step order="4">Design lifecycle and event handling before layout, widgets, styling, or async details.</Step>
    <Step order="5">Keep rendering deterministic and full-frame; compute expensive derived data outside render.</Step>
    <Step order="6">Add or recommend tests for event-to-action mapping, update logic, selection clamping, small terminal sizes, error states, and snapshot-stable screens/widgets.</Step>
    <Step order="7">Verify with permitted checks; re-read changed files or proposed snippets; report commands actually run; explicitly name anything unverified.</Step>
  </Execution-Procedure>
  <Accuracy-Controls>
    <Control>State the assumed Ratatui/Crossterm version whenever advice depends on API shape.</Control>
    <Control>Prefer project-local patterns over generic examples unless the existing pattern is unsafe.</Control>
    <Control>Keep examples paste-ready and scoped; include imports only when they clarify compilation.</Control>
    <Control>For bug fixes, identify the failure mode, the lifecycle/event/rendering invariant affected, and the verification that would catch recurrence.</Control>
    <Control>For reviews, map findings to the checklist categories: lifecycle, events, state/architecture, rendering, async, testing, performance, and UX/accessibility.</Control>
  </Accuracy-Controls>
  <Verification-Loop>
    <Action>For repository edits, re-read modified code and compare against the lifecycle, event, rendering, async, testing, performance, and UX checklists below.</Action>
    <Action>Run only verification commands allowed by the caller or project mode. If cargo commands are disallowed, use textual inspection and report that build/test execution remains unverified.</Action>
    <Action>For UI-visible behavior, prefer a real terminal/manual smoke check or snapshot/TestBackend validation when allowed.</Action>
    <Action>Before final response, confirm that no forbidden complexity or unsafe terminal behavior was introduced.</Action>
  </Verification-Loop>
  <Output-Contract>
    <Required-Output>State the task classification, assumed or observed Ratatui/Crossterm versions, what changed or what guidance was applied, files/areas affected, lifecycle/event/rendering risks considered, verification performed with actual results, and unverified items or follow-up checks.</Required-Output>
  </Output-Contract>
  <Progressive-References>
    <Purpose>Keep this SKILL.md as the concise execution contract. Load reference files only when their technical depth is relevant to the user task.</Purpose>
    <Loading-Rules>
      <Rule file="references/baseline-and-setup.md">Load for new apps, dependency/version questions, crate selection, setup, terminal lifecycle, alternate screen/raw mode, panic/error cleanup, or baseline Ratatui source-of-truth checks.</Rule>
      <Rule file="references/architecture-events-async.md">Load for architecture selection, input/event loops, action/message routing, background work, async integration, cancellation, state transitions, or multi-screen routing.</Rule>
      <Rule file="references/rendering-layout-widgets.md">Load for rendering, Frame/Buffer behavior, layout, styling, text, built-in/stateful/custom widgets, accessibility, forms, popups, overlays, or terminal portability.</Rule>
      <Rule file="references/testing-performance-errors.md">Load for snapshot testing, TestBackend, error handling, logging, troubleshooting, flicker, performance, or code review checklists.</Rule>
      <Rule file="references/migration-and-patterns.md">Load for tui-rs migration, no_std/modular crate usage, file organization, implementation snippets, agent behavior defaults, or final response patterns.</Rule>
    </Loading-Rules>
    <Preservation-Note>The files under references/ contain the moved Reference-Material sections from the previous monolithic skill. Do not treat absence from this live contract as deletion of technical guidance.</Preservation-Note>
  </Progressive-References>
</Ratatui-Rust-Development>
```
