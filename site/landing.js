(() => {
  "use strict";

  function setupCopy() {
    const button = document.querySelector("[data-copy-install]");
    const command = document.querySelector("#install-command");
    const status = document.querySelector("#copy-status[role='status']");
    if (!button || !command || !status) return;
    if (!window.isSecureContext || !navigator.clipboard?.writeText) return;

    button.hidden = false;
    button.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(command.textContent.trim());
        status.textContent = "Install command copied.";
      } catch {
        status.textContent = "Copy failed. Select the command manually.";
      }
    });
  }

  function setupReveals(onReveal) {
    const items = [...document.querySelectorAll("[data-reveal]")];
    if (!items.length || !("IntersectionObserver" in window)) return;

    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        entry.target.classList.add("is-visible");
        observer.unobserve(entry.target);
        onReveal?.();
      }
    }, { rootMargin: "0px 0px -8%", threshold: 0.08 });

    for (const item of items) observer.observe(item);
  }

  // Synthetic session played in the hero terminal. Runs only while the terminal is on screen,
  // the tab is visible, motion is allowed, and "Pause motion" is off. Without JS the welcome stays.
  // Card titles follow src/tui/transcript_cards: "Agent …" while streaming, "Reasoning", "Tool • exit N".
  const DEMO_SPINNER = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"];
  const DEMO_START_SECONDS = 12 * 3600 + 3 * 60 + 4;
  // Files the session touches. Edits and writes feed the Changes tab (src/tui/diff/render.rs).
  const DEMO_SOURCES = {
    "src/session.ts": [
      "import { readSession } from \"./store\";",
      "",
      "export const SESSION_TTL = 30 * 60 * 1000;",
      "",
      "export function loadSession(id: string) {",
      "  return load(id);",
      "}",
      "",
      "function load(id: string) {",
      "  return readSession(id) ?? null;",
      "}",
      "",
      "function loadSaved(id: string, now = Date.now()) {",
      "  const session = readSession(id);",
      "  if (!session || session.expiresAt <= now) return null;",
      "  return session;",
      "}",
    ],
    "tests/session.test.ts": [
      "import { test, expect } from \"vitest\";",
      "import { loadSession, SESSION_TTL } from \"../src/session\";",
      "import { saveSession } from \"../src/store\";",
      "import { fixedClock } from \"./clock\";",
      "",
      "const now = Date.parse(\"2026-01-01T00:00:00Z\");",
      "",
      "test(\"restores saved sessions\", () => {",
      "  saveSession({ id: \"a41f\", expiresAt: now + SESSION_TTL });",
      "  expect(loadSession(\"a41f\")?.id).toBe(\"a41f\");",
      "});",
      "",
      "test(\"rejects expired sessions\", () => {",
      "  saveSession({ id: \"a41f\", expiresAt: now + SESSION_TTL });",
      "  const clock = fixedClock(now);",
      "  clock.install();",
      "  expect(loadSession(\"a41f\")).toBeNull();",
      "});",
    ],
  };
  const DEMO_RELOAD_TEST = [
    "import { test } from \"vitest\";",
    "import request from \"supertest\";",
    "import { createApp } from \"../src/app\";",
    "import { SESSION_TTL } from \"../src/session\";",
    "import { saveSession } from \"../src/store\";",
    "",
    "test(\"reload returns 401 for expired session\", async () => {",
    "  saveSession({ id: \"b7c2\", expiresAt: Date.now() - SESSION_TTL });",
    "  await request(createApp())",
    "    .get(\"/session/reload\")",
    "    .set(\"Cookie\", [\"sid=b7c2\"])",
    "    .expect(401);",
    "});",
  ];
  const DEMO_TURNS = [
    {
      prompt: "Expired sessions still restore after reload. Fix it and run the tests.",
      steps: [
        { reasoning: "Restore probably skips the expiry check. Find every place that loads a session." },
        { tool: "grep loadSession src", title: "Grep • 3 matches", intent: "Find every session loader", ms: 900, body: "\"loadSession\"\nin src\nsrc/routes.ts:3:import { loadSession } from \"./session\";\nsrc/routes.ts:12:  loadSession(req.params.id)\nsrc/session.ts:5:export function loadSession(id: string) {" },
        { tool: "read src/session.ts, src/routes.ts", title: "Read • 2 resources", intent: "Inspect session loading and routes", ms: 1100, files: [["src/session.ts", "R"], ["src/routes.ts", "R"]], body: "✓ src/session.ts • 17 lines\n✓ src/routes.ts • 18 lines" },
        { reasoning: "loadSession() calls load(id), which ignores expiresAt. loadSaved(id) already checks it, so route through that." },
        { tool: "hash_edit src/session.ts", title: "Hash Edit • +1 −1", intent: "Check expiry when restoring", ms: 1000, files: [["src/session.ts", "E"]], edit: ["src/session.ts", "  return load(id);", "  return loadSaved(id);"], body: [["Updated src/session.ts\n"], ["-  return load(id);\n", "tui-removed"], ["+  return loadSaved(id);", "tui-added"]] },
        { tool: "bash npm test", title: "Bash • exit 1", intent: "Run the test suite", ms: 2400, failed: true, body: "npm test" },
        { reasoning: "The code is right now. The expiry test starts its clock inside the TTL, so the session never expires. Fix the fixture." },
        { tool: "read tests/session.test.ts", title: "Read", intent: "Inspect the expiry test", ms: 900, files: [["tests/session.test.ts", "R"]], body: "tests/session.test.ts • 18 lines" },
        { tool: "hash_edit tests/session.test.ts", title: "Hash Edit • +1 −1", intent: "Start the test clock past the TTL", ms: 1000, files: [["tests/session.test.ts", "E"]], edit: ["tests/session.test.ts", "  const clock = fixedClock(now);", "  const clock = fixedClock(now + SESSION_TTL + 1);"], body: [["Updated tests/session.test.ts\n"], ["-  const clock = fixedClock(now);\n", "tui-removed"], ["+  const clock = fixedClock(now + SESSION_TTL + 1);", "tui-added"]] },
        { tool: "bash npm test", title: "Bash • exit 0", intent: "Rerun the test suite", ms: 2200, body: "npm test" },
        { agent: "Fixed. loadSession() now calls loadSaved(id), which rejects sessions past expiresAt.\n\nThe expiry test could never fail: its clock started inside the TTL. It now starts past it.\n\nTests: 2 passed." },
      ],
    },
    {
      prompt: "Add a test for the reload route too.",
      steps: [
        { reasoning: "Cover the route itself: reloading with an expired session id should return 401. Load the project's testing skill first." },
        { tool: "read skill://api-testing", title: "Read", intent: "Load the api-testing skill", ms: 800, skill: "api-testing", body: "skill://api-testing" },
        { reasoning: "The skill wants supertest. Check how it sends a session cookie." },
        { tool: "web search supertest send cookie header", title: "Web Search", intent: "Find how supertest sends cookies", ms: 1800, meta: "5 results", body: "supertest send cookie header\n1. supertest README · .set(\"Cookie\", [\"sid=…\"])\n2. Testing Express sessions with supertest" },
        { tool: "read src/routes.ts", title: "Read", intent: "Inspect the reload route", ms: 800, files: [["src/routes.ts", "R"]], body: "src/routes.ts • 18 lines" },
        { tool: "write tests/reload.test.ts", title: `Write • ${DEMO_RELOAD_TEST.join("\n").length + 1} bytes`, intent: "Add the reload route test", ms: 1100, files: [["tests/reload.test.ts", "W"]], write: ["tests/reload.test.ts", DEMO_RELOAD_TEST], body: "tests/reload.test.ts" },
        { tool: "bash npm test", title: "Bash • exit 0", intent: "Run the test suite", ms: 2200, body: "npm test" },
        { tool: "bash npm run lint", title: "Bash • exit 0", intent: "Run lint", ms: 1500, body: "npm run lint" },
        { agent: "Added tests/reload.test.ts, following the api-testing skill. It reloads with an expired session cookie through supertest and expects 401.\n\nAll 3 tests pass and lint is clean." },
      ],
    },
  ];

  function setupSessionDemo() {
    const screen = document.querySelector(".tui-screen");
    const transcript = screen?.querySelector(".tui-transcript");
    const promptText = screen?.querySelector(".tui-prompt-text");
    const status = screen?.querySelector(".tui-prompt-status");
    const usage = screen?.querySelector(".tui-prompt-usage");
    const activityEmpty = screen?.querySelector(".tui-activity-body");
    const filesEmpty = screen?.querySelector(".tui-files-body");
    if (!transcript || !promptText || !status || !usage || !activityEmpty || !filesEmpty) return;
    if (!("IntersectionObserver" in window)) return;

    const pause = document.querySelector("input#pause-motion");
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
    const initialStatus = status.innerHTML;
    const initialUsage = usage.innerHTML;
    const activityList = el("ul", "tui-activity-list");
    const filesTree = el("pre", "tui-files-tree");
    const skillsBox = el("div", "tui-skills");
    const skillsList = el("pre");
    const filesHeading = el("p", "tui-files-heading", "Files");
    skillsBox.append(el("span", "tui-skills-title", "Loaded skills (load count)"), skillsList);
    skillsBox.hidden = filesHeading.hidden = true;
    activityEmpty.after(activityList);
    filesEmpty.before(skillsBox, filesHeading);
    filesEmpty.after(filesTree);

    // Changes view: Files · Original · Diff (old → new), shown in place of Transcript.
    const tabGroup = screen.querySelector(".tui-tabs");
    const diffView = el("div", "tui-diff");
    diffView.tabIndex = 0;
    diffView.setAttribute("role", "region");
    diffView.setAttribute("aria-label", "Changes preview, scroll horizontally on small screens");
    const diffPane = (title) => {
      const pane = el("section", "tui-diff-pane");
      const lines = el("pre", "tui-diff-lines");
      lines.tabIndex = 0;
      lines.setAttribute("role", "region");
      lines.setAttribute("aria-label", `${title}, scrollable preview`);
      pane.append(el("h3", "tui-panel-title", title), lines);
      diffView.append(pane);
      return lines;
    };
    const diffFiles = diffPane("Files · /repo");
    const diffOriginal = diffPane("Original");
    const diffChanged = diffPane("Diff (old → new)");
    diffFiles.parentElement.append(el("span", "tui-diff-refresh", "[Refresh · F5]"));
    tabGroup.before(diffView);

    // Static markup becomes real buttons only when JS runs.
    const toButton = (node) => {
      const button = el("button", node.className);
      button.type = "button";
      button.append(...node.childNodes);
      for (const [key, value] of Object.entries(node.dataset)) button.dataset[key] = value;
      node.replaceWith(button);
      return button;
    };
    const tabButtons = {};
    for (const tab of tabGroup.querySelectorAll("[data-tab]")) {
      const button = toButton(tab);
      tabButtons[button.dataset.tab] = button;
      button.addEventListener("click", () => showTab(button.dataset.tab));
    }
    const diffBadge = tabButtons.changes.querySelector(".tui-tab-badge");
    let activeTab = "transcript";
    let unseenChanges = false;
    let selectedPath = null;

    // Header panels (src/tui/render/header.rs, modals.rs): toggles stack panels in opening order; Pin narrows Transcript.
    const panelStack = screen.querySelector(".tui-panels");
    const panels = Object.fromEntries([...panelStack.querySelectorAll("[data-panel]")].map((panel) => [panel.dataset.panel, panel]));
    const toggles = Object.fromEntries([...screen.querySelectorAll(".tui-toggle")].map((toggle) => {
      const button = toButton(toggle);
      button.addEventListener("click", () => togglePanel(button.dataset.panel));
      return [button.dataset.panel, button];
    }));
    const pinButton = toButton(screen.querySelector(".tui-pin"));
    pinButton.addEventListener("click", togglePin);
    for (const close of panelStack.querySelectorAll(".tui-panel-close")) {
      const panelName = close.closest("[data-panel]").dataset.panel;
      toButton(close).addEventListener("click", () => togglePanel(panelName));
    }
    let pinOpenedAll = false;

    function openPanelNames() {
      return [...panelStack.children].filter((panel) => !panel.hidden).map((panel) => panel.dataset.panel);
    }

    function togglePanel(name) {
      const panel = panels[name];
      if (panel.hidden) panelStack.append(panel);
      panel.hidden = !panel.hidden;
      if (panel.hidden && panel.contains(document.activeElement)) toggles[name].focus();
      if (!openPanelNames().length) { screen.classList.remove("is-pinned"); pinOpenedAll = false; }
      renderPanels();
    }

    // Pinning with none open opens all three; unpinning closes panels that pin opened.
    function togglePin() {
      const pinned = !screen.classList.contains("is-pinned");
      if (pinned && !openPanelNames().length) {
        for (const panel of Object.values(panels)) { panel.hidden = false; panelStack.append(panel); }
        pinOpenedAll = true;
      } else if (!pinned) {
        if (pinOpenedAll) for (const panel of Object.values(panels)) panel.hidden = true;
        pinOpenedAll = false;
      }
      screen.classList.toggle("is-pinned", pinned);
      renderPanels();
    }

    function renderPanels() {
      for (const [name, button] of Object.entries(toggles)) {
        const open = !panels[name].hidden;
        button.textContent = `[${open ? "•" : " "}] ${button.dataset.label}`;
        button.className = `tui-toggle ${open ? "tui-accent" : "tui-muted"}`;
        button.setAttribute("aria-pressed", String(open));
      }
      const pinned = screen.classList.contains("is-pinned");
      pinButton.className = `tui-pin ${pinned ? "tui-accent" : "tui-muted"}`;
      pinButton.setAttribute("aria-pressed", String(pinned));
    }
    renderPanels();

    let onScreen = false;
    let resume = null;
    let spinnerFrame = 0;
    let session = null;

    const running = () => onScreen && !document.hidden && !pause?.checked && !reducedMotion.matches;
    const reconcile = () => {
      if (running() && resume) { resume(); resume = null; }
    };

    // Waits `ms` of unpaused time, so pausing freezes the session mid-step.
    async function wait(ms) {
      while (ms > 0) {
        if (!running()) await new Promise((resolve) => { resume = resolve; });
        const slice = Math.min(ms, 83);
        await new Promise((resolve) => setTimeout(resolve, slice));
        ms -= slice;
        if (session) session.elapsedMs += slice;
      }
    }

    function el(tag, className, text) {
      const node = document.createElement(tag);
      if (className) node.className = className;
      if (text) node.textContent = text;
      return node;
    }

    function spinner() {
      return el("span", "tui-cyan tui-spinner", DEMO_SPINNER[spinnerFrame]);
    }

    function clockTime() {
      const total = DEMO_START_SECONDS + Math.floor(session.elapsedMs / 1000);
      return [3600, 60, 1].map((unit, index) => String(Math.floor(total / unit) % (index ? 60 : 24)).padStart(2, "0")).join(":");
    }

    function scrollTranscript() {
      transcript.scrollTop = transcript.scrollHeight;
    }

    function formatTokens(count) {
      return count >= 1000 ? `${(count / 1000).toFixed(1)}k` : String(count);
    }

    function renderUsage() {
      const seconds = Math.floor(session.elapsedMs / 1000);
      const percent = Math.round((session.tokensIn / 272000) * 100);
      const bar = [...Array(10)].map((_, cell) => (cell < Math.round(percent / 10) ? "#" : cell === 8 ? "|" : ".")).join("");
      usage.replaceChildren(
        `Session: ${Math.floor(seconds / 60)}m${String(seconds % 60).padStart(2, "0")}s • `,
        el("span", "tui-cyan", `${formatTokens(session.tokensIn)}(in)`), " ",
        el("span", "tui-accent", `${formatTokens(session.tokensOut)}(out)`), " ",
        el("span", "tui-green", session.tokensIn && session.tokensCached ? `${Math.round((session.tokensCached / session.tokensIn) * 100)}%(cache)` : "—(cache)"),
        ` • Current Ctx: ${percent}% [${bar}] 272k • `,
        el("span", "tui-cyan", "Compact at 80%"),
      );
    }

    // Session files pane: one level of folders, colored by strongest flag (E > W > R).
    // Session files pane (src/tui/state/session_files.rs): loaded-skills box and "Files" heading, then
    // one level of folders, colored by strongest flag (E > W > R).
    function renderFiles() {
      const paths = [...session.files.keys()].sort();
      const folders = [...new Set(paths.map((path) => path.split("/")[0]))];
      skillsBox.hidden = filesHeading.hidden = !session.skills.size;
      skillsList.textContent = [...session.skills].map(([skill, count]) => ` • ${skill} (${count})`).join("\n");
      filesTree.replaceChildren();
      folders.forEach((folder, folderIndex) => {
        const lastFolder = folderIndex === folders.length - 1;
        if (folderIndex) filesTree.append("\n");
        filesTree.append(`${lastFolder ? "└── " : "├── "}${folder}/`);
        const children = paths.filter((path) => path.startsWith(`${folder}/`));
        children.forEach((path, index) => {
          const flags = session.files.get(path);
          const color = flags.includes("E") ? "tui-yellow" : flags.includes("W") ? "tui-green" : "tui-accent";
          const branch = `${lastFolder ? "    " : "│   "}${index === children.length - 1 ? "└── " : "├── "}`;
          filesTree.append("\n", el("span", color, `${branch}${path.slice(folder.length + 1)} ${flags.join(" ")}`));
        });
      });
      filesEmpty.hidden = paths.length > 0;
    }

    function addTokens(tokensIn, tokensOut, tokensCached) {
      session.tokensIn += tokensIn;
      session.tokensOut += tokensOut;
      session.tokensCached += tokensCached;
      renderUsage();
    }

    function reset() {
      session = { elapsedMs: 0, tokensIn: 0, tokensOut: 0, tokensCached: 0, files: new Map(), skills: new Map(), changes: new Map() };
      screen.classList.remove("is-simulating");
      transcript.replaceChildren();
      activityList.replaceChildren();
      filesTree.replaceChildren();
      skillsBox.hidden = filesHeading.hidden = true;
      activityEmpty.hidden = false;
      filesEmpty.hidden = false;
      promptText.textContent = "";
      status.innerHTML = initialStatus;
      usage.innerHTML = initialUsage;
      unseenChanges = false;
      renderTabs();
      renderDiff();
    }

    function showTab(name) {
      activeTab = name;
      if (name === "changes") unseenChanges = false;
      screen.classList.toggle("is-diff", name === "changes");
      renderTabs();
      renderDiff();
    }

    // The ● marks unseen changes while Transcript is active (src/tui/render.rs).
    function renderTabs() {
      for (const [name, button] of Object.entries(tabButtons)) {
        button.classList.toggle("tui-tab-active", name === activeTab);
        button.setAttribute("aria-pressed", String(name === activeTab));
      }
      diffBadge.hidden = !unseenChanges || activeTab === "changes";
      tabButtons.changes.setAttribute("aria-label", diffBadge.hidden ? "Changes" : "Changes, unseen changes");
      tabGroup.setAttribute("aria-label", `View tabs, ${activeTab === "changes" ? "Changes" : "Transcript"} selected`);
    }

    // Whole-file rows, context included; removals precede additions (similar::iter_all_changes).
    function diffRows(before, after) {
      const common = Array.from({ length: before.length + 1 }, () => new Array(after.length + 1).fill(0));
      for (let i = before.length - 1; i >= 0; i--) {
        for (let j = after.length - 1; j >= 0; j--) {
          common[i][j] = before[i] === after[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
        }
      }
      const rows = [];
      let i = 0;
      let j = 0;
      while (i < before.length || j < after.length) {
        if (i < before.length && j < after.length && before[i] === after[j]) rows.push({ prefix: " ", old: ++i, new: ++j, text: after[j - 1] });
        else if (j >= after.length || (i < before.length && common[i + 1][j] >= common[i][j + 1])) rows.push({ prefix: "-", old: ++i, text: before[i - 1] });
        else rows.push({ prefix: "+", new: ++j, text: after[j - 1] });
      }
      return rows;
    }

    function sourceLine(gutter, text, className) {
      const row = el("span", className);
      row.append(el("span", className ? "" : "tui-dim", gutter), text);
      return row;
    }

    function renderDiff() {
      const paths = [...session.changes.keys()].sort();
      diffFiles.replaceChildren();
      diffOriginal.replaceChildren();
      diffChanged.replaceChildren();
      if (!paths.length) {
        diffOriginal.textContent = "No working-tree changes";
        return;
      }
      if (!paths.includes(selectedPath)) selectedPath = paths[0];
      let folder = null;
      for (const path of paths) {
        const [dir, name] = path.split("/");
        if (dir !== folder) diffFiles.append(el("span", "", `${dir}/`));
        folder = dir;
        const { flag } = session.changes.get(path);
        const color = flag === "W" ? "tui-green" : "tui-yellow";
        const row = el("button", "tui-diff-file");
        row.type = "button";
        row.append(el("b", color, `${flag} `), el("span", path === selectedPath ? "tui-diff-selected" : color, `  ${name}`));
        row.addEventListener("click", () => { selectedPath = path; renderDiff(); });
        diffFiles.append(row);
      }
      const { original, current } = session.changes.get(selectedPath);
      const rows = diffRows(original, current);
      const removed = new Set(rows.filter((row) => row.prefix === "-").map((row) => row.old));
      const oldDigits = String(Math.max(original.length, 1)).length;
      const newDigits = String(Math.max(current.length, 1)).length;
      original.forEach((text, index) => {
        diffOriginal.append(sourceLine(`${String(index + 1).padStart(oldDigits)} `, text, removed.has(index + 1) ? "tui-removed" : ""));
      });
      for (const row of rows) {
        const gutter = `${String(row.old ?? "").padStart(oldDigits)} ${String(row.new ?? "").padStart(newDigits)}${row.prefix}`;
        diffChanged.append(sourceLine(gutter, row.text, { "+": "tui-added", "-": "tui-removed" }[row.prefix] ?? ""));
      }
    }

    function recordChange(path, change) {
      session.changes.set(path, change);
      unseenChanges = activeTab !== "changes";
      renderTabs();
      renderDiff();
    }

    // Transcript card: header band (title left, time right) over a body band.
    function addCard(kind, title) {
      const card = el("div", `tui-band tui-band-${kind}`);
      const header = el("div", "tui-band-header");
      const label = el("span", "", title);
      header.append(label, el("span", "tui-dim", clockTime()));
      const body = el("pre", "tui-band-body");
      card.append(header, body);
      transcript.append(card);
      scrollTranscript();
      return { label, body };
    }

    async function streamText(node, text, msPerWord) {
      for (const word of text.split(/(?<=\s)/)) {
        node.append(word);
        scrollTranscript();
        await wait(msPerWord);
      }
    }

    function addUserCard(text) {
      const card = el("div", "tui-user");
      card.append(el("span", "tui-dim", `${clockTime()} | `), `User: ${text}`);
      transcript.append(card);
      scrollTranscript();
    }

    async function runReasoning(text) {
      const { body } = addCard("reasoning", "Reasoning");
      await streamText(body, text, 60);
      addTokens(0, 70, 0);
      await wait(400);
    }

    async function runAgent(text) {
      const { label, body } = addCard("agent", "Agent …");
      await streamText(body, text, 75);
      label.textContent = "Agent";
      addTokens(9600, 220, 8400);
    }

    // Body order (src/tui/transcript_cards/visual_lines/card.rs): metadata, Intent box, blank row, body.
    async function runTool(step) {
      const headerIcon = spinner();
      const { label, body } = addCard("tool", "");
      label.replaceChildren(headerIcon, ` ${step.title.split(" • ")[0]}`);
      const intent = el("span", "tui-intent", `Intent: ${step.intent}`);
      body.append(intent);

      const rowIcon = spinner();
      const row = el("li");
      row.append(el("span", "tui-dim", `${clockTime()} •`), " ", rowIcon, ` ${step.tool}`);
      activityList.append(row);
      activityEmpty.hidden = true;

      await wait(step.ms);
      if (step.meta) intent.before(el("span", "tui-dim tui-card-meta", `  ${step.meta}`));
      const parts = typeof step.body === "string" ? [[step.body]] : step.body;
      body.append("\n");
      for (const [text, className] of parts) body.append(className ? el("span", className, text) : text);
      label.lastChild.textContent = ` ${step.title}`;
      for (const icon of [headerIcon, rowIcon]) {
        icon.className = step.failed ? "tui-removed" : "tui-success";
        icon.textContent = step.failed ? "✗" : "✓";
      }
      for (const [path, flag] of step.files ?? []) {
        const flags = session.files.get(path) ?? [];
        if (!flags.includes(flag)) session.files.set(path, [...flags, flag]);
      }
      if (step.skill) session.skills.set(step.skill, (session.skills.get(step.skill) ?? 0) + 1);
      if (step.files || step.skill) renderFiles();
      if (step.edit) {
        const [path, from, to] = step.edit;
        const change = session.changes.get(path) ?? { flag: "E", original: DEMO_SOURCES[path], current: DEMO_SOURCES[path] };
        recordChange(path, { ...change, current: change.current.map((line) => (line === from ? to : line)) });
      }
      if (step.write) recordChange(step.write[0], { flag: "W", original: [], current: step.write[1] });
      addTokens(2400, 90, 2000);
      scrollTranscript();
      await wait(450);
    }

    async function typePrompt(text) {
      for (const character of text) {
        promptText.textContent += character;
        await wait(character === " " ? 70 : 38);
      }
      await wait(600);
      promptText.textContent = "";
    }

    async function play() {
      reset();
      await wait(1800);
      for (const [turnIndex, turn] of DEMO_TURNS.entries()) {
        await typePrompt(turn.prompt);
        screen.classList.add("is-simulating");
        addUserCard(turn.prompt);
        status.replaceChildren(spinner(), " working ", el("span", "tui-dim", "[Alt-C]"), " to cancel");
        addTokens(turnIndex ? 14800 : 9800, 0, turnIndex ? 13600 : 0);
        await wait(1000);
        for (const step of turn.steps) {
          if (step.reasoning) await runReasoning(step.reasoning);
          else if (step.agent) await runAgent(step.agent);
          else await runTool(step);
        }
        status.replaceChildren(el("b", "tui-accent tui-run-complete", "run complete"));
        if (turnIndex < DEMO_TURNS.length - 1) await wait(2500);
      }
    }

    // One shared ticker animates every spinner and the session clock.
    setInterval(() => {
      if (!running() || !screen.classList.contains("is-simulating")) return;
      spinnerFrame = (spinnerFrame + 1) % DEMO_SPINNER.length;
      for (const node of screen.querySelectorAll(".tui-spinner")) node.textContent = DEMO_SPINNER[spinnerFrame];
      renderUsage();
    }, 83);

    new IntersectionObserver(([entry]) => {
      onScreen = entry.isIntersecting;
      reconcile();
    }, { threshold: 0.2 }).observe(screen);
    pause?.addEventListener("change", reconcile);
    document.addEventListener("visibilitychange", reconcile);
    reducedMotion.addEventListener?.("change", reconcile);

    screen.setAttribute("aria-label", "Mission Control, simulated session with synthetic content");
    const caption = document.querySelector(".tui-demo-caption");
    if (caption) caption.textContent = "Simulated session · synthetic content";

    play();
  }

  // Camera stops along the page. Each stage is fully active when its element sits near the upper third of the viewport.
  const GALAXY_STAGES = [
    // Hero: tilted wide shot framed behind the terminal.
    { selector: null, distance: 2.4, pitch: 0.42, yaw: 0, roll: -0.2, shiftX: 0, shiftY: -0.3, targetX: 0, targetY: 0, targetZ: 0, brightness: 1, clusters: 0, coreGlow: 0.62 },
    // Visibility: dip into the disk and glide along an arm.
    { selector: "#activity-tree", distance: 1.75, pitch: 0.3, yaw: 0.85, roll: 0.1, shiftX: 0.05, shiftY: 0.08, targetX: 0.12, targetY: 0, targetZ: 0.08, brightness: 1.3, clusters: 0, coreGlow: 0.7 },
    // Diff review: settle into a flat top-down view.
    { selector: ".diff-card", distance: 1.15, pitch: 1.4, yaw: 1.7, roll: 0, shiftX: 0, shiftY: 0, targetX: 0, targetY: 0, targetZ: 0, brightness: 1.45, clusters: 0, coreGlow: 0.6 },
    // Agents: subagent clusters break away and orbit the core.
    { selector: "#agents", distance: 2.3, pitch: 0.55, yaw: 2.5, roll: 0.22, shiftX: 0.55, shiftY: 0, targetX: 0, targetY: 0, targetZ: 0, brightness: 0.95, clusters: 1, coreGlow: 0.7 },
    // Install: pull back to the whole galaxy with a brighter core.
    { selector: "#install", distance: 3.4, pitch: 0.8, yaw: 3.4, roll: -0.12, shiftX: 0, shiftY: 0.05, targetX: 0, targetY: 0, targetZ: 0, brightness: 1.15, clusters: 0.35, coreGlow: 1.8 },
  ];
  const CAMERA_KEYS = Object.keys(GALAXY_STAGES[0]).filter((key) => key !== "selector");

  const STAR_KIND = { disk: 0, bulge: 1, cluster: 2, background: 3, nebula: 4 };
  const ARM_COUNT = 4;
  const ARM_TWIST = 3.4;
  const CLUSTER_COUNT = 5;

  const GALAXY_VERTEX_SHADER = `#version 300 es
precision highp float;
layout(location = 0) in vec4 a_orbit;
layout(location = 1) in vec4 a_look;
uniform mat4 u_viewProjection;
uniform float u_time;
uniform float u_pixelScale;
uniform float u_maxPointSize;
uniform float u_brightness;
uniform float u_clusters;
uniform float u_coreGlow;
uniform float u_pulseRadius;
uniform float u_nebulaStrength;
uniform vec3 u_coreColor;
uniform vec3 u_innerColor;
uniform vec3 u_outerColor;
uniform vec3 u_haloColor;
out vec3 v_color;
out float v_alpha;
out float v_falloff;

vec3 rotateY(vec3 p, float angle) {
  float c = cos(angle);
  float s = sin(angle);
  return vec3(c * p.x - s * p.z, p.y, s * p.x + c * p.z);
}

void main() {
  float kind = a_orbit.w;
  float radius = a_orbit.x;
  float size = a_look.x;
  float tone = a_look.y;
  float phase = a_look.z;
  float extra = a_look.w;
  vec3 position;
  vec3 color;
  float alpha;
  v_falloff = 5.0;

  if (kind < 0.5 || kind > 3.5) {
    // Disk stars and nebula haze: rigid pattern rotation plus a small wobble, so arms never wind up.
    float angle = a_orbit.y + u_time * 0.035 + 0.04 * sin(u_time * (0.2 + extra * 0.3) + phase);
    position = vec3(cos(angle) * radius, a_orbit.z, sin(angle) * radius);
    vec3 armColor = mix(u_innerColor, u_outerColor, smoothstep(0.15, 0.95, radius + (tone - 0.5) * 0.4));
    color = mix(u_coreColor, armColor, smoothstep(0.02, 0.3, radius));
    alpha = kind < 0.5 ? 0.8 : 0.06 * u_nebulaStrength;
    if (kind > 3.5) v_falloff = 2.2;
    if (kind < 0.5 && tone > 0.94) color = mix(color, vec3(1.0), 0.55);
  } else if (kind < 1.5) {
    float angle = a_orbit.y + u_time * 0.11;
    position = vec3(cos(angle) * radius, a_orbit.z, sin(angle) * radius);
    color = mix(u_coreColor, u_innerColor, tone * 0.5);
    alpha = 0.7 * u_coreGlow;
    size *= mix(1.0, u_coreGlow, 0.5);
  } else if (kind < 2.5) {
    // Subagent clusters: collapse into the core until u_clusters releases them.
    float orbitRadius = 0.95 + extra * 0.1;
    float orbitAngle = extra * 1.2566 + u_time * (0.16 - extra * 0.018);
    float inclination = (extra - 2.0) * 0.28;
    vec3 center = vec3(cos(orbitAngle) * orbitRadius, sin(orbitAngle) * orbitRadius * sin(inclination), sin(orbitAngle) * orbitRadius * cos(inclination));
    position = (rotateY(a_orbit.xyz, u_time * 0.6) + center) * u_clusters;
    color = mod(extra, 2.0) < 0.5 ? u_outerColor : u_coreColor;
    alpha = 1.1 * smoothstep(0.0, 0.5, u_clusters);
    radius = length(position.xz);
  } else {
    position = a_orbit.xyz;
    color = mix(u_haloColor, u_outerColor, tone * 0.5);
    alpha = 0.45 + 0.35 * tone;
  }

  if ((kind < 1.5 || kind > 3.5) && u_pulseRadius > -1.0) {
    float ring = exp(-pow((radius - u_pulseRadius) * 11.0, 2.0)) * (1.0 - clamp(u_pulseRadius / 1.3, 0.0, 1.0));
    alpha += ring * 0.9;
    size *= 1.0 + ring * 0.8;
  }

  float twinkle = 0.72 + 0.28 * sin(u_time * (0.8 + extra * 1.6) + phase);
  gl_Position = u_viewProjection * vec4(position, 1.0);
  float pointSize = size * u_pixelScale / max(gl_Position.w, 0.05);
  alpha *= clamp(pointSize / 1.6, 0.0, 1.0) * smoothstep(0.05, 0.35, gl_Position.w);
  gl_PointSize = clamp(pointSize, 1.6, u_maxPointSize);
  v_color = color;
  v_alpha = alpha * twinkle * u_brightness;
}`;

  const GALAXY_FRAGMENT_SHADER = `#version 300 es
precision mediump float;
in vec3 v_color;
in float v_alpha;
in float v_falloff;
out vec4 outColor;

void main() {
  vec2 p = gl_PointCoord * 2.0 - 1.0;
  float d = dot(p, p);
  if (d > 1.0) discard;
  float a = v_alpha * exp(-d * v_falloff) * (1.0 - d);
  outColor = vec4(v_color * a, a);
}`;

  const GALAXY_UNIFORMS = ["u_viewProjection", "u_time", "u_pixelScale", "u_maxPointSize", "u_brightness", "u_clusters", "u_coreGlow", "u_pulseRadius", "u_nebulaStrength", "u_coreColor", "u_innerColor", "u_outerColor", "u_haloColor"];

  function gaussian() {
    return Math.sqrt(-2 * Math.log(1 - Math.random())) * Math.cos(2 * Math.PI * Math.random());
  }

  const armAngle = (radius) => Math.floor(Math.random() * ARM_COUNT) * (2 * Math.PI / ARM_COUNT) + radius * ARM_TWIST;

  // Kinds are mixed randomly per star, so any prefix of the buffer is a representative sample for adaptive quality.
  function createStars(count) {
    const orbit = new Float32Array(count * 4);
    const look = new Float32Array(count * 4);
    for (let index = 0; index < count; index += 1) {
      const pick = Math.random();
      let values;
      let size;
      let extra = Math.random();
      if (pick < 0.035) {
        const radius = 0.08 + 0.9 * Math.pow(Math.random(), 1.2);
        values = [radius, armAngle(radius) + gaussian() * 0.3, gaussian() * 0.03, STAR_KIND.nebula];
        size = 30 + Math.random() * 55;
      } else if (pick < 0.11) {
        const y = Math.random() * 2 - 1;
        const theta = Math.random() * Math.PI * 2;
        const distance = 5 + Math.random() * 5;
        const ring = Math.sqrt(1 - y * y) * distance;
        values = [Math.cos(theta) * ring, y * distance, Math.sin(theta) * ring, STAR_KIND.background];
        size = 0.8 + Math.pow(Math.random(), 6) * 3;
      } else if (pick < 0.17) {
        values = [gaussian() * 0.05, gaussian() * 0.05, gaussian() * 0.05, STAR_KIND.cluster];
        size = 1.6 + Math.random() * 2.2;
        extra = Math.floor(Math.random() * CLUSTER_COUNT);
      } else if (pick < 0.31) {
        const x = gaussian() * 0.11;
        const z = gaussian() * 0.11;
        values = [Math.hypot(x, z), Math.atan2(z, x), gaussian() * 0.07, STAR_KIND.bulge];
        size = 1 + Math.pow(Math.random(), 3) * 2.5;
      } else {
        const radius = 0.04 + 0.96 * Math.pow(Math.random(), 1.3);
        const angle = Math.random() < 0.22 ? Math.random() * Math.PI * 2 : armAngle(radius) + gaussian() * 0.16;
        values = [Math.max(0.01, radius + gaussian() * 0.025), angle, gaussian() * 0.03 * (1.15 - radius), STAR_KIND.disk];
        size = 0.9 + Math.pow(Math.random(), 5) * 3.6;
      }
      orbit.set(values, index * 4);
      look.set([size, Math.random(), Math.random() * Math.PI * 2, extra], index * 4);
    }
    return { count, orbit, look };
  }

  function compileShader(gl, type, source) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (gl.getShaderParameter(shader, gl.COMPILE_STATUS)) return shader;
    console.warn("Galaxy shader failed:", gl.getShaderInfoLog(shader));
    gl.deleteShader(shader);
    return null;
  }

  function createGalaxyRenderer(gl, stars) {
    const vertex = compileShader(gl, gl.VERTEX_SHADER, GALAXY_VERTEX_SHADER);
    const fragment = compileShader(gl, gl.FRAGMENT_SHADER, GALAXY_FRAGMENT_SHADER);
    if (!vertex || !fragment) return null;
    const program = gl.createProgram();
    gl.attachShader(program, vertex);
    gl.attachShader(program, fragment);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      console.warn("Galaxy program failed:", gl.getProgramInfoLog(program));
      return null;
    }

    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    for (const [location, data] of [[0, stars.orbit], [1, stars.look]]) {
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
      gl.enableVertexAttribArray(location);
      gl.vertexAttribPointer(location, 4, gl.FLOAT, false, 0, 0);
    }
    gl.bindVertexArray(null);

    const uniforms = Object.fromEntries(GALAXY_UNIFORMS.map((name) => [name, gl.getUniformLocation(program, name)]));
    const maxPointSize = Math.min(256, gl.getParameter(gl.ALIASED_POINT_SIZE_RANGE)?.[1] || 64);
    return { program, vao, uniforms, maxPointSize };
  }

  function perspectiveMatrix(fovY, aspect, near, far) {
    const f = 1 / Math.tan(fovY / 2);
    const rangeInverse = 1 / (near - far);
    return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (near + far) * rangeInverse, -1, 0, 0, 2 * near * far * rangeInverse, 0];
  }

  function lookAtMatrix(eye, target) {
    const normalize = (v) => { const length = Math.hypot(...v) || 1; return v.map((value) => value / length); };
    const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    const z = normalize(eye.map((value, index) => value - target[index]));
    const x = normalize(cross([0, 1, 0], z));
    const y = cross(z, x);
    return [x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, -dot(x, eye), -dot(y, eye), -dot(z, eye), 1];
  }

  function multiplyMatrices(a, b) {
    const out = new Array(16);
    for (let column = 0; column < 4; column += 1) {
      for (let row = 0; row < 4; row += 1) {
        let sum = 0;
        for (let k = 0; k < 4; k += 1) sum += a[k * 4 + row] * b[column * 4 + k];
        out[column * 4 + row] = sum;
      }
    }
    return out;
  }

  function readHexColor(style, name, fallback) {
    const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(style.getPropertyValue(name).trim());
    if (!match) return fallback;
    const hex = match[1].length === 3 ? [...match[1]].map((c) => c + c).join("") : match[1];
    return [0, 2, 4].map((offset) => parseInt(hex.slice(offset, offset + 2), 16) / 255);
  }

  function readGalaxyPalette() {
    const style = getComputedStyle(document.documentElement);
    return {
      light: style.colorScheme === "light",
      core: readHexColor(style, "--accent-bright", [0.96, 0.76, 0.91]),
      inner: readHexColor(style, "--accent", [0.8, 0.65, 0.97]),
      outer: readHexColor(style, "--theme-accent-secondary", [0.45, 0.78, 0.93]),
      halo: readHexColor(style, "--text", [0.8, 0.84, 0.96]),
    };
  }

  const smoothstep = (t) => { const x = Math.min(1, Math.max(0, t)); return x * x * (3 - 2 * x); };

  function setupGalaxy() {
    const canvas = document.querySelector("canvas#galaxy-field");
    if (!canvas) return null;
    const gl = canvas.getContext("webgl2", { alpha: true, antialias: false, depth: false, premultipliedAlpha: true, powerPreference: "high-performance" });
    if (!gl) return null;

    const pause = document.querySelector("input#pause-motion");
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    const forced = window.matchMedia("(forced-colors: active)");
    const compact = window.matchMedia("(max-width: 700px), (pointer: coarse)").matches;
    const stars = createStars(compact ? 18000 : 48000);
    const minimumStarCount = 8000;
    let renderer = createGalaxyRenderer(gl, stars);
    if (!renderer) return null;

    let palette = readGalaxyPalette();
    let drawCount = stars.count;
    let pixelRatioCap = 2;
    let width = 0;
    let height = 0;
    let stops = [];
    let frameId = 0;
    let lastNow = 0;
    let animationTime = 0;
    let pulseStart = -Infinity;
    let contextLost = false;
    let slowFrameTime = 0;
    let measuredFrames = 0;
    const camera = { ...GALAXY_STAGES[0] };
    const pointer = { x: 0, y: 0, smoothX: 0, smoothY: 0 };

    function resize() {
      width = canvas.clientWidth;
      height = canvas.clientHeight;
      const dpr = Math.min(window.devicePixelRatio || 1, pixelRatioCap);
      const pixelWidth = Math.round(width * dpr);
      const pixelHeight = Math.round(height * dpr);
      if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
        canvas.width = pixelWidth;
        canvas.height = pixelHeight;
      }
    }

    function measureStageAnchors() {
      const maxScroll = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
      stops = [];
      for (const stage of GALAXY_STAGES) {
        const element = stage.selector ? document.querySelector(stage.selector) : null;
        if (stage.selector && !element) continue;
        const raw = element ? element.getBoundingClientRect().top + window.scrollY - window.innerHeight * 0.35 : 0;
        const previous = stops.at(-1)?.anchor ?? -1;
        stops.push({ stage, anchor: Math.max(previous + 1, Math.min(maxScroll, Math.max(0, raw))) });
      }
    }

    function stageTargetForScroll(scroll) {
      let index = 0;
      while (index < stops.length - 1 && scroll >= stops[index + 1].anchor) index += 1;
      const from = stops[index];
      const to = stops[index + 1];
      if (!to) return from.stage;
      const t = smoothstep((scroll - from.anchor) / (to.anchor - from.anchor));
      return Object.fromEntries(CAMERA_KEYS.map((key) => [key, from.stage[key] + (to.stage[key] - from.stage[key]) * t]));
    }

    function draw(deltaSeconds, snapCamera) {
      if (contextLost || !width || !height) return;
      const target = reduced.matches ? GALAXY_STAGES[0] : stageTargetForScroll(window.scrollY);
      const ease = snapCamera ? 1 : 1 - Math.exp(-deltaSeconds * 2.8);
      for (const key of CAMERA_KEYS) camera[key] += (target[key] - camera[key]) * ease;
      const pointerEase = 1 - Math.exp(-deltaSeconds * 2);
      pointer.smoothX += (pointer.x - pointer.smoothX) * pointerEase;
      pointer.smoothY += (pointer.y - pointer.smoothY) * pointerEase;

      const yaw = camera.yaw + pointer.smoothX * 0.14;
      const pitch = Math.min(1.5, Math.max(-0.2, camera.pitch + pointer.smoothY * 0.07));
      const focus = [camera.targetX, camera.targetY, camera.targetZ];
      const eye = [
        focus[0] + camera.distance * Math.cos(pitch) * Math.sin(yaw),
        focus[1] + camera.distance * Math.sin(pitch),
        focus[2] + camera.distance * Math.cos(pitch) * Math.cos(yaw),
      ];
      const aspect = width / height;
      const fovY = aspect < 1 ? 2 * Math.atan(Math.tan(0.436) / Math.max(aspect, 0.6)) : 0.872;
      const projection = perspectiveMatrix(fovY, aspect, 0.02, 40);
      projection[8] = -camera.shiftX;
      projection[9] = -camera.shiftY;
      const c = Math.cos(camera.roll);
      const s = Math.sin(camera.roll);
      const roll = [c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
      const viewProjection = multiplyMatrices(projection, multiplyMatrices(roll, lookAtMatrix(eye, focus)));

      const pulseRadius = (animationTime - pulseStart) * 0.55;
      const { uniforms } = renderer;
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.useProgram(renderer.program);
      gl.bindVertexArray(renderer.vao);
      gl.enable(gl.BLEND);
      // Additive light on dark themes; premultiplied "over" so stars stay visible on light themes.
      gl.blendFunc(gl.ONE, palette.light ? gl.ONE_MINUS_SRC_ALPHA : gl.ONE);
      gl.uniformMatrix4fv(uniforms.u_viewProjection, false, viewProjection);
      gl.uniform1f(uniforms.u_time, animationTime);
      gl.uniform1f(uniforms.u_pixelScale, 3 * (canvas.height / Math.max(height, 1)) * Math.max(0.75, height / 900));
      gl.uniform1f(uniforms.u_maxPointSize, renderer.maxPointSize);
      gl.uniform1f(uniforms.u_brightness, camera.brightness * (palette.light ? 0.55 : 1));
      gl.uniform1f(uniforms.u_clusters, camera.clusters);
      gl.uniform1f(uniforms.u_coreGlow, camera.coreGlow);
      gl.uniform1f(uniforms.u_pulseRadius, pulseRadius <= 1.4 ? pulseRadius : -10);
      // Dust haze reads as a smudge on light backgrounds; keep only stars there.
      gl.uniform1f(uniforms.u_nebulaStrength, palette.light ? 0 : 1);
      gl.uniform3fv(uniforms.u_coreColor, palette.core);
      gl.uniform3fv(uniforms.u_innerColor, palette.inner);
      gl.uniform3fv(uniforms.u_outerColor, palette.outer);
      gl.uniform3fv(uniforms.u_haloColor, palette.halo);
      gl.drawArrays(gl.POINTS, 0, drawCount);
      gl.bindVertexArray(null);
    }

    // Sheds stars, then resolution, when frames run consistently slower than ~42fps.
    function adaptQualityToFrameTime(deltaSeconds) {
      slowFrameTime += deltaSeconds;
      measuredFrames += 1;
      if (measuredFrames < 120) return;
      const average = slowFrameTime / measuredFrames;
      slowFrameTime = 0;
      measuredFrames = 0;
      if (average <= 1 / 42) return;
      if (drawCount > minimumStarCount) drawCount = Math.max(minimumStarCount, Math.floor(drawCount * 0.7));
      else if (pixelRatioCap > 1) { pixelRatioCap = 1; resize(); }
    }

    const enabled = () => !document.hidden && !pause?.checked && !reduced.matches && !forced.matches && !contextLost && width > 0 && height > 0;

    function stop() {
      if (frameId) cancelAnimationFrame(frameId);
      frameId = 0;
      lastNow = 0;
    }

    function tick(now) {
      frameId = 0;
      if (!enabled()) return stop();
      const deltaSeconds = lastNow ? Math.min((now - lastNow) / 1000, 0.1) : 0;
      lastNow = now;
      animationTime += deltaSeconds;
      if (deltaSeconds) adaptQualityToFrameTime(deltaSeconds);
      draw(deltaSeconds, false);
      frameId = requestAnimationFrame(tick);
    }

    function renderStill() {
      if (!forced.matches) draw(0, reduced.matches);
    }

    function reconcile() {
      if (enabled()) {
        if (!frameId) frameId = requestAnimationFrame(tick);
        return;
      }
      stop();
      renderStill();
    }

    resize();
    measureStageAnchors();
    Object.assign(camera, stageTargetForScroll(window.scrollY));

    pause?.addEventListener("change", reconcile);
    document.addEventListener("visibilitychange", reconcile);
    for (const query of [reduced, forced]) {
      if (query.addEventListener) query.addEventListener("change", reconcile);
      else query.addListener(reconcile);
    }
    window.addEventListener("magi-theme-change", () => {
      palette = readGalaxyPalette();
      if (!enabled()) renderStill();
    });
    if (window.matchMedia("(pointer: fine)").matches) {
      window.addEventListener("pointermove", (event) => {
        pointer.x = event.clientX / window.innerWidth * 2 - 1;
        pointer.y = event.clientY / window.innerHeight * 2 - 1;
      }, { passive: true });
    }
    canvas.addEventListener("webglcontextlost", (event) => {
      event.preventDefault();
      contextLost = true;
      stop();
    });
    canvas.addEventListener("webglcontextrestored", () => {
      renderer = createGalaxyRenderer(gl, stars);
      contextLost = !renderer;
      reconcile();
    });

    const onLayoutChange = () => {
      resize();
      measureStageAnchors();
      reconcile();
    };
    if ("ResizeObserver" in window) {
      const observer = new ResizeObserver(onLayoutChange);
      observer.observe(canvas);
      observer.observe(document.body);
    } else {
      window.addEventListener("resize", onLayoutChange);
    }
    window.addEventListener("load", measureStageAnchors, { once: true });

    reconcile();
    return {
      pulse() {
        if (!enabled() || animationTime - pulseStart < 3) return;
        pulseStart = animationTime;
      },
    };
  }

  function init() {
    setupCopy();
    setupSessionDemo();
    const galaxy = setupGalaxy();
    setupReveals(galaxy?.pulse);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
