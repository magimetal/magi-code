(() => {
  const input = document.querySelector("[data-doc-search]");
  if (input) {
    const cards = [...document.querySelectorAll("[data-doc-card]")];
    const categories = [...document.querySelectorAll(".docs-category")];
    const status = document.querySelector("[data-search-status]");
    input.closest("label").hidden = false;
    status.hidden = false;

    input.addEventListener("input", () => {
      const query = input.value.trim().toLocaleLowerCase();
      let visible = 0;
      for (const card of cards) {
        const matches = !query || card.dataset.search.includes(query);
        card.hidden = !matches;
        if (matches) visible += 1;
      }
      for (const category of categories) {
        category.hidden = !category.querySelector("[data-doc-card]:not([hidden])");
      }
      status.textContent = query ? `${visible} ${visible === 1 ? "document" : "documents"} found.` : "";
    });
  }

  for (const region of document.querySelectorAll(".docs-toc-scroll")) {
    const links = region.querySelector(".docs-toc-links");
    const updateScrollIndicators = () => {
      region.classList.toggle("can-scroll-up", links.scrollTop > 1);
      region.classList.toggle("can-scroll-down", links.scrollTop + links.clientHeight < links.scrollHeight - 1);
    };
    links.addEventListener("scroll", updateScrollIndicators, { passive: true });
    if ("ResizeObserver" in window) new ResizeObserver(updateScrollIndicators).observe(links);
    updateScrollIndicators();
  }

  const tableOfContentsLinks = [...document.querySelectorAll(".docs-toc-links a")];
  const tableOfContentsHeadings = tableOfContentsLinks
    .map(link => ({ link, heading: document.getElementById(decodeURIComponent(link.hash.slice(1))) }))
    .filter(item => item.heading);
  if (tableOfContentsHeadings.length) {
    let updateQueued = false;
    const updateCurrentSection = () => {
      updateQueued = false;
      const marker = Math.min(160, window.innerHeight * 0.25);
      let current = tableOfContentsHeadings[0];
      for (const item of tableOfContentsHeadings) {
        if (item.heading.getBoundingClientRect().top > marker) break;
        current = item;
      }
      if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 2) {
        current = tableOfContentsHeadings.at(-1);
      }
      for (const { link } of tableOfContentsHeadings) link.removeAttribute("aria-current");
      current.link.setAttribute("aria-current", "location");
    };
    const queueCurrentSectionUpdate = () => {
      if (updateQueued) return;
      updateQueued = true;
      requestAnimationFrame(updateCurrentSection);
    };
    document.addEventListener("scroll", queueCurrentSectionUpdate, { passive: true });
    window.addEventListener("resize", queueCurrentSectionUpdate, { passive: true });
    updateCurrentSection();
  }

  const languageNames = {
    bash: "Shell", sh: "Shell", json: "JSON", md: "Markdown",
    python: "Python", text: "Text", toml: "TOML", xml: "XML",
  };
  const tokenRules = {
    json: [
      ["tok-key", /"(?:\\.|[^"\\])*"(?=\s*:)/], ["tok-string", /"(?:\\.|[^"\\])*"/],
      ["tok-literal", /\b(?:true|false|null)\b/], ["tok-number", /-?\b\d+(?:\.\d+)?(?:e[+-]?\d+)?\b/i],
    ],
    sh: [
      ["tok-comment", /#[^\n]*/], ["tok-string", /'(?:[^']*)'|"(?:\\.|[^"\\])*"/],
      ["tok-variable", /\$\{?[A-Za-z_][A-Za-z0-9_]*\}?/],
      ["tok-keyword", /\b(?:case|do|done|elif|else|esac|fi|for|function|if|in|then|until|while)\b/],
      ["tok-option", /(?:^|\s)--?[A-Za-z][\w-]*/], ["tok-number", /\b\d+\b/],
    ],
    python: [
      ["tok-comment", /#[^\n]*/], ["tok-string", /(?:[rubf]{0,2})(?:'''[\s\S]*?'''|"""[\s\S]*?"""|'(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*")/i],
      ["tok-decorator", /@[A-Za-z_][\w.]*/],
      ["tok-keyword", /\b(?:and|as|assert|async|await|break|case|class|continue|def|del|elif|else|except|finally|for|from|global|if|import|in|is|lambda|match|nonlocal|not|or|pass|raise|return|try|while|with|yield)\b/],
      ["tok-literal", /\b(?:False|None|True)\b/], ["tok-number", /\b(?:0x[\da-f]+|\d+(?:\.\d+)?)\b/i],
    ],
    toml: [
      ["tok-comment", /#[^\n]*/], ["tok-string", /'(?:[^']*)'|"(?:\\.|[^"\\])*"/],
      ["tok-section", /^\s*\[{1,2}[^\]\n]+\]{1,2}/], ["tok-key", /^\s*[A-Za-z0-9_.-]+(?=\s*=)/],
      ["tok-literal", /\b(?:false|true)\b/], ["tok-number", /\b\d+(?:\.\d+)?\b/],
    ],
    xml: [
      ["tok-comment", /<!--[\s\S]*?-->/], ["tok-string", /"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'/],
      ["tok-tag", /<\/?[A-Za-z_][\w:.-]*|\/?>/], ["tok-key", /\b[A-Za-z_:][\w:.-]*(?=\s*=)/],
    ],
    md: [
      ["tok-comment", /<!--[\s\S]*?-->/], ["tok-code", /`[^`\n]+`/],
      ["tok-heading", /^#{1,6}\s+[^\n]+/], ["tok-list", /^\s*(?:[-+*]|\d+\.)\s+/],
      ["tok-link", /\[[^\]]+\]\([^)]+\)/], ["tok-strong", /\*\*[^*]+\*\*/],
    ],
  };
  tokenRules.bash = tokenRules.sh;

  const highlight = (code, language) => {
    const rules = tokenRules[language];
    if (!rules) return;
    const matcher = new RegExp(rules.map(([, pattern]) => `(${pattern.source})`).join("|"), "gmi");
    const source = code.textContent;
    const fragment = document.createDocumentFragment();
    let cursor = 0;
    for (const match of source.matchAll(matcher)) {
      fragment.append(source.slice(cursor, match.index));
      const token = document.createElement("span");
      const ruleIndex = match.slice(1).findIndex(value => value !== undefined);
      token.className = rules[ruleIndex][0];
      token.textContent = match[0];
      fragment.append(token);
      cursor = match.index + match[0].length;
    }
    fragment.append(source.slice(cursor));
    code.replaceChildren(fragment);
  };

  for (const pre of document.querySelectorAll(".docs-article pre")) {
    const code = pre.querySelector(":scope > code");
    if (!code) continue;
    const language = [...code.classList].find(name => name.startsWith("language-"))?.slice(9) || "text";
    const source = code.textContent;
    highlight(code, language);

    const block = document.createElement("div");
    block.className = "docs-code-block";
    if (window.isSecureContext && navigator.clipboard?.writeText) {
      const status = document.createElement("p");
      status.className = "docs-copy-status";
      status.setAttribute("role", "status");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "docs-copy-button";
      button.textContent = "⧉";
      button.title = "Copy code";
      button.setAttribute("aria-label", `Copy ${languageNames[language] || language} code`);
      let resetTimer;
      button.addEventListener("click", async () => {
        if (button.getAttribute("aria-busy") === "true") return;
        window.clearTimeout(resetTimer);
        button.setAttribute("aria-busy", "true");
        try {
          await navigator.clipboard.writeText(source);
          button.textContent = "✓";
          button.title = "Copied";
          status.textContent = "Code copied.";
        } catch {
          button.textContent = "!";
          button.title = "Copy failed";
          status.textContent = "Copy failed. Select the code and copy it manually.";
        } finally {
          button.removeAttribute("aria-busy");
        }
        resetTimer = window.setTimeout(() => {
          button.textContent = "⧉";
          button.title = "Copy code";
        }, 1800);
      });
      block.append(button, status);
    }

    pre.before(block);
    block.prepend(pre);
  }
})();
