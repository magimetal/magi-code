#!/usr/bin/env python3
"""Build static technical documentation pages from docs/features Markdown.

Uses only Python standard library. Generated files live under site/docs and should be
committed so Cloudflare Pages can continue serving site/ without a build step.
"""

from __future__ import annotations

import hashlib
import html
import re
import shutil
import sys
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "docs" / "features"
OUTPUT = ROOT / "site" / "docs"
REPOSITORY_BLOB = "https://github.com/magimetal/magi-code/blob/main/"
SITE_ORIGIN = "https://magi-code.app"

CATEGORIES: list[tuple[str, list[str]]] = [
    ("Getting started", [
        "installation-and-updates", "provider-authentication", "claude-subscription",
        "antigravity-subscription",
        "configuration", "troubleshooting", "security",
    ]),
    ("Mission Control", [
        "commands-and-interfaces", "mission-control-tui", "prompt-history",
        "diff-review", "runtime-theming", "terminal-images",
    ]),
    ("Sessions and agents", [
        "sessions-context-cache", "session-summarizer", "progressive-session-maintenance", "side-agent",
        "instructions-prompts-skills-and-agents", "parallel-subagents",
    ]),
    ("Tools and integrations", [
        "tools-and-safety", "listen-audio", "code-mode", "mcp-stdio-tools",
        "tool-call-hooks", "jev-and-internal-tooling",
    ]),
    ("Local clients", [
        "local-agent-handoff", "local-agent-discovery-handoff", "local-agent-selection-handoff",
        "local-agent-protocol", "local-agent-extensions",
        "local-agent-tool-cards-handoff", "local-agent-tool-cards",
        "local-agent-client-tools", "local-agent-service-turns",
    ]),
    ("Tool-card contracts", [
        "tool-card-projection", "resource-operation-card-facts",
        "execution-task-card-facts", "web-image-control-card-facts",
    ]),
    ("Maintainer references", [
        "prompt-construction", "session-replay-reuse", "verification", "profiling-benchmarks",
        "duplicate-detection", "prompt-cache-audit-scripts", "cpu-hotspot-profiling",
        "memory-usage-profiling", "repeated-setup-benchmarks", "tool-output-measurement",
        "release-notes",
    ]),
]

@dataclass(frozen=True)
class Document:
    source: Path
    slug: str
    title: str
    description: str
    route: str


def slugify(value: str) -> str:
    value = re.sub(r"<[^>]+>", "", value)
    value = re.sub(r"[`*_~]", "", value).lower().strip()
    value = re.sub(r"[^\w\s-]", "", value, flags=re.UNICODE)
    return re.sub(r"[-\s]+", "-", value).strip("-") or "section"


def document_slug(path: Path) -> str:
    relative = path.relative_to(SOURCE).with_suffix("")
    if relative.name == "README":
        return ""
    return "/".join(relative.parts)


def route_for_slug(slug: str) -> str:
    return "/docs/" if not slug else f"/docs/{slug}/"


def plain_text(markdown: str) -> str:
    markdown = re.sub(r"!\[([^\]]*)\]\([^)]+\)", r"\1", markdown)
    markdown = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", markdown)
    markdown = re.sub(r"[`*]|~~", "", markdown)
    return re.sub(r"\s+", " ", markdown).strip()


def first_heading(markdown: str, fallback: str) -> str:
    match = re.search(r"^#\s+(.+)$", markdown, re.MULTILINE)
    return plain_text(match.group(1)) if match else fallback


def first_description(markdown: str) -> str:
    blocks = re.split(r"\n\s*\n", markdown)
    for block in blocks:
        text = block.strip()
        if not text or text.startswith(("#", "[", "```", "|", "- ", "1. ", "<!--")):
            continue
        text = plain_text(text)
        if len(text) > 220:
            text = text[:217].rsplit(" ", 1)[0].rstrip(" ,;:") + "…"
        return text
    return "Technical behavior, configuration, limits, and implementation details."


def discover_documents() -> list[Document]:
    documents = []
    for path in sorted(SOURCE.rglob("*.md")):
        if path.name == "TEMPLATE.md":
            continue
        markdown = path.read_text(encoding="utf-8")
        slug = document_slug(path)
        title = first_heading(markdown, path.stem.replace("-", " ").title())
        description = first_description(markdown)
        if path.parent.name == "release-notes":
            title = f"magi-code {path.stem}"
            description = f"Published release notes for magi-code {path.stem}."
        documents.append(Document(
            source=path,
            slug=slug,
            title=title,
            description=description,
            route=route_for_slug(slug),
        ))
    return documents


def resolve_link(target: str, source: Path) -> str:
    if target.startswith(("http://", "https://", "mailto:", "#")):
        return target
    raw_path, separator, fragment = target.partition("#")
    if not raw_path:
        return f"#{fragment}"
    if Path(raw_path).name == "TEMPLATE.md":
        repository_relative = (source.parent / raw_path).resolve().relative_to(ROOT.resolve())
        destination = REPOSITORY_BLOB + quote(repository_relative.as_posix())
        return destination + (f"#{fragment}" if separator else "")
    candidate = (source.parent / raw_path).resolve()
    try:
        relative = candidate.relative_to(SOURCE.resolve())
    except ValueError:
        try:
            repository_relative = candidate.relative_to(ROOT.resolve())
            destination = REPOSITORY_BLOB + quote(repository_relative.as_posix())
        except ValueError:
            destination = target
    else:
        if candidate.suffix == ".md":
            slug = document_slug(SOURCE / relative)
            destination = route_for_slug(slug)
        else:
            destination = route_for_slug(document_slug(SOURCE / relative))
    return destination + (f"#{fragment}" if separator else "")


def render_inline(text: str, source: Path) -> str:
    placeholders: list[str] = []

    def preserve(value: str) -> str:
        placeholders.append(value)
        return f"\x00{len(placeholders) - 1}\x00"

    def code(match: re.Match[str]) -> str:
        return preserve(f"<code>{html.escape(match.group(1))}</code>")

    text = re.sub(r"`([^`]+)`", code, text)
    text = html.escape(text, quote=False)

    def link(match: re.Match[str]) -> str:
        label, target = match.group(1), html.unescape(match.group(2))
        href = html.escape(resolve_link(target, source), quote=True)
        return preserve(f'<a href="{href}">{label}</a>')

    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", link, text)
    text = re.sub(
        r"&lt;(https?://[^&]+)&gt;",
        lambda match: preserve(f'<a href="{html.escape(html.unescape(match.group(1)), quote=True)}">{match.group(1)}</a>'),
        text,
    )
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<!\*)\*([^*]+)\*(?!\*)", r"<em>\1</em>", text)
    text = re.sub(r"~~([^~]+)~~", r"<del>\1</del>", text)
    for index, value in reversed(list(enumerate(placeholders))):
        text = text.replace(f"\x00{index}\x00", value)
    return text


def split_table_row(line: str) -> list[str]:
    line = line.strip().strip("|")
    return [cell.strip().replace(r"\|", "|") for cell in re.split(r"(?<!\\)\|", line)]


def is_table_separator(line: str) -> bool:
    cells = split_table_row(line)
    return bool(cells) and all(re.fullmatch(r":?-{3,}:?", cell) for cell in cells)


def is_block_start(lines: list[str], index: int) -> bool:
    line = lines[index]
    stripped = line.strip()
    if not stripped:
        return True
    if re.match(r"^(?:`{3,}|~{3,})", stripped) or re.match(r"^#{1,6}\s", stripped):
        return True
    if re.match(r"^(?:[-+*]|\d+\.)\s+", stripped):
        return True
    if stripped == "---":
        return True
    return index + 1 < len(lines) and "|" in line and is_table_separator(lines[index + 1])


def render_list(lines: list[str], index: int, source: Path) -> tuple[str, int]:
    first = re.match(r"^(\s*)([-+*]|\d+\.)\s+(.+)$", lines[index])
    assert first
    ordered = first.group(2).endswith(".")
    tag = "ol" if ordered else "ul"
    base_indent = len(first.group(1).expandtabs(4))
    items: list[str] = []
    while index < len(lines):
        match = re.match(r"^(\s*)([-+*]|\d+\.)\s+(.+)$", lines[index])
        if not match or match.group(2).endswith(".") != ordered:
            break
        indent = len(match.group(1).expandtabs(4))
        if indent != base_indent:
            break
        content = match.group(3)
        index += 1
        continuation: list[str] = []
        while index < len(lines) and lines[index].strip() and not re.match(r"^\s*(?:[-+*]|\d+\.)\s+", lines[index]):
            if len(lines[index]) - len(lines[index].lstrip()) <= base_indent:
                break
            continuation.append(lines[index].strip())
            index += 1
        if continuation:
            content += " " + " ".join(continuation)
        items.append(f"<li>{render_inline(content, source)}</li>")
    return f"<{tag}>" + "".join(items) + f"</{tag}>", index


def render_markdown(markdown: str, source: Path) -> tuple[str, list[tuple[int, str, str]]]:
    lines = markdown.splitlines()
    output: list[str] = []
    headings: list[tuple[int, str, str]] = []
    used_ids: dict[str, int] = {}
    index = 0
    while index < len(lines):
        line = lines[index]
        stripped = line.strip()
        if not stripped:
            index += 1
            continue
        if stripped.startswith("<!--"):
            while index < len(lines) and "-->" not in lines[index]:
                index += 1
            index += 1 if index < len(lines) else 0
            continue
        fence = re.match(r"^(`{3,}|~{3,})(.*)$", stripped)
        if fence:
            marker = fence.group(1)
            language = fence.group(2).strip()
            index += 1
            code_lines = []
            while index < len(lines) and not re.match(rf"^\s*{re.escape(marker[0])}{{{len(marker)},}}\s*$", lines[index]):
                code_lines.append(lines[index])
                index += 1
            index += 1 if index < len(lines) else 0
            language_class = f' class="language-{html.escape(language, quote=True)}"' if language else ""
            output.append(f'<pre tabindex="0"><code{language_class}>{html.escape(chr(10).join(code_lines))}</code></pre>')
            continue
        heading = re.match(r"^(#{1,6})\s+(.+)$", stripped)
        if heading:
            level = len(heading.group(1))
            title = heading.group(2).strip()
            base_id = slugify(title)
            count = used_ids.get(base_id, 0)
            used_ids[base_id] = count + 1
            heading_id = base_id if count == 0 else f"{base_id}-{count}"
            headings.append((level, plain_text(title), heading_id))
            if level == 1:
                output.append(f'<h1 id="{heading_id}">{render_inline(title, source)}</h1>')
            else:
                output.append(f'<h{level} id="{heading_id}"><a href="#{heading_id}" aria-label="Link to this section">{render_inline(title, source)}</a></h{level}>')
            index += 1
            continue
        if stripped == "---":
            output.append("<hr>")
            index += 1
            continue
        if index + 1 < len(lines) and "|" in line and is_table_separator(lines[index + 1]):
            headers = split_table_row(line)
            index += 2
            rows = []
            while index < len(lines) and "|" in lines[index] and lines[index].strip():
                rows.append(split_table_row(lines[index]))
                index += 1
            head = "".join(f"<th scope=\"col\">{render_inline(cell, source)}</th>" for cell in headers)
            body = "".join("<tr>" + "".join(f"<td>{render_inline(cell, source)}</td>" for cell in row) + "</tr>" for row in rows)
            output.append(f'<div class="docs-table" tabindex="0" role="region" aria-label="Scrollable table"><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></div>')
            continue
        if re.match(r"^(?:[-+*]|\d+\.)\s+", stripped):
            rendered, index = render_list(lines, index, source)
            output.append(rendered)
            continue
        paragraph = [stripped]
        index += 1
        while index < len(lines) and not is_block_start(lines, index):
            paragraph.append(lines[index].strip())
            index += 1
        output.append(f"<p>{render_inline(' '.join(paragraph), source)}</p>")
    return "\n".join(output), headings


def grouped_documents(documents: list[Document]) -> list[tuple[str, list[Document]]]:
    by_slug = {document.slug: document for document in documents}
    grouped = []
    claimed = {slug for _, slugs in CATEGORIES for slug in slugs}
    for category, slugs in CATEGORIES:
        grouped.append((category, [by_slug[slug] for slug in slugs if slug in by_slug]))
    release_children = [document for document in documents if document.slug.startswith("release-notes/")]
    if release_children:
        grouped.append(("Versioned release notes", release_children))
    remaining = [document for document in documents if document.slug and document.slug not in claimed and not document.slug.startswith("release-notes/")]
    if remaining:
        raise ValueError("Uncategorized documentation: " + ", ".join(document.slug for document in remaining))
    return grouped


def header() -> str:
    return '''<a class="skip-link" href="#main">Skip to content</a>
<header class="site-header"><div class="container nav-layout">
<a class="wordmark" href="/" aria-label="magi-code home"><svg class="brand-mark" viewBox="0 0 32 32" aria-hidden="true" width="30" height="30"><path d="M4 27V5h5l7 11L23 5h5v22h-5V14l-7 10-7-10v13Z" fill="currentColor"/></svg>magi-code<span class="wordmark-cursor" aria-hidden="true">_</span></a>
<nav class="primary-nav" aria-label="Main navigation"><a href="/">Home</a><a href="/features/">Features</a><a href="/docs/" aria-current="page">Documentation</a></nav>
<a class="source-link" href="https://github.com/magimetal/magi-code">GitHub <span aria-hidden="true">↗</span></a>
</div></header>'''


def footer() -> str:
    return '''<footer class="site-footer"><div class="container footer-layout"><a class="wordmark footer-wordmark" href="/">magi-code<span class="wordmark-cursor" aria-hidden="true">_</span></a><p>A little closer to the code.</p><nav aria-label="Footer navigation"><a href="/features/">Features</a><a href="/docs/">Documentation</a><a href="https://github.com/magimetal/magi-code">GitHub ↗</a><a href="https://github.com/magimetal/magi-code/blob/main/LICENSE">License: AGPL-3.0-or-later</a></nav></div></footer>'''


def page_shell(title: str, description: str, canonical: str, body: str) -> str:
    escaped_title = html.escape(title)
    escaped_description = html.escape(description, quote=True)
    return f'''<!doctype html>
<!-- Generated by scripts/build_site_docs.py; edit docs/features Markdown instead. -->
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="theme-color" content="#11111b">
<meta name="description" content="{escaped_description}"><meta property="og:type" content="article"><meta property="og:site_name" content="magi-code"><meta property="og:title" content="{escaped_title} | magi-code docs"><meta property="og:description" content="{escaped_description}"><meta property="og:url" content="{SITE_ORIGIN}{canonical}">
<link rel="canonical" href="{SITE_ORIGIN}{canonical}"><link rel="icon" type="image/svg+xml" href="/assets/favicon.svg"><script src="/theme.js"></script><link rel="stylesheet" href="/styles.css"><link rel="stylesheet" href="/docs.css"><script src="/docs.js" defer></script><title>{escaped_title} | magi-code docs</title></head>
<body>{header()}{body}{footer()}</body></html>\n'''


def sidebar(groups: list[tuple[str, list[Document]]], current: str) -> str:
    sections = []
    for category, documents in groups:
        if category == "Versioned release notes":
            continue
        links = []
        category_is_current = False
        for document in documents:
            is_current = document.slug == current or current.startswith(f"{document.slug}/")
            category_is_current |= is_current
            active = ' aria-current="page"' if document.slug == current else ""
            links.append(f'<a href="{document.route}"{active}>{html.escape(document.title)}</a>')
        opened = " open" if category_is_current else ""
        sections.append(f'<details class="docs-nav-group"{opened}><summary>{html.escape(category)}</summary><div>{"".join(links)}</div></details>')
    content = "".join(sections)
    return f'<aside class="docs-sidebar" aria-label="Technical documentation">{content}</aside><details class="docs-mobile-nav"><summary>Browse documentation</summary><nav aria-label="Technical documentation">{content}</nav></details>'


def table_of_contents(headings: list[tuple[int, str, str]]) -> str:
    links = [f'<a class="toc-level-{level}" href="#{heading_id}">{html.escape(title)}</a>' for level, title, heading_id in headings if level in (2, 3)]
    if not links:
        return ""
    return f'<aside class="docs-toc" aria-label="On this page"><h2>On this page</h2><div class="docs-toc-scroll"><nav class="docs-toc-links" aria-label="Page sections">{"".join(links)}</nav></div></aside>'


def render_document(document: Document, groups: list[tuple[str, list[Document]]], ordered: list[Document]) -> str:
    markdown = document.source.read_text(encoding="utf-8")
    article, headings = render_markdown(markdown, document.source)
    position = ordered.index(document)
    previous = ordered[position - 1] if position else None
    following = ordered[position + 1] if position + 1 < len(ordered) else None
    pager = '<nav class="docs-pager" aria-label="Adjacent documentation">'
    pager += f'<a href="{previous.route}"><span>Previous</span>{html.escape(previous.title)}</a>' if previous else '<span></span>'
    pager += f'<a href="{following.route}"><span>Next</span>{html.escape(following.title)}</a>' if following else '<span></span>'
    pager += "</nav>"
    source_path = document.source.relative_to(ROOT).as_posix()
    body = f'''<main id="main" class="docs-layout container">
{sidebar(groups, document.slug)}
<article class="docs-article"><p class="docs-breadcrumb"><a href="/docs/">Technical documentation</a> / Reference</p>{article}<p class="docs-source"><a href="{REPOSITORY_BLOB}{source_path}">Edit this page on GitHub ↗</a></p>{pager}</article>
{table_of_contents(headings)}
</main>'''
    return page_shell(document.title, document.description, document.route, body)


def render_index(groups: list[tuple[str, list[Document]]]) -> str:
    category_sections = []
    for category, documents in groups:
        cards = "".join(
            f'<a class="docs-card" href="{document.route}" data-doc-card data-search="{html.escape((document.title + " " + document.description).lower(), quote=True)}"><h3>{html.escape(document.title)}</h3><p>{html.escape(document.description)}</p><span>Read reference →</span></a>'
            for document in documents
        )
        category_sections.append(f'<section class="docs-category"><h2>{html.escape(category)}</h2><div class="docs-card-grid">{cards}</div></section>')
    body = f'''<main id="main">
<section class="docs-hero"><div class="container"><p class="eyebrow">Technical documentation</p><h1>Exact behavior.<br><span>One searchable reference.</span></h1><p>Settings, limits, storage, integration contracts, security boundaries, and implementation details for magi-code.</p><label class="docs-search" hidden><span>Find a document</span><input type="search" placeholder="Search titles and descriptions" data-doc-search autocomplete="off"></label><p class="docs-search-status" data-search-status role="status" hidden></p></div></section>
<div class="container docs-index" data-doc-index>{''.join(category_sections)}</div>
</main>'''
    return page_shell("Technical documentation", "Technical reference for magi-code settings, behavior, limits, storage, security, and integrations.", "/docs/", body)


def output_path(document: Document) -> Path:
    return OUTPUT / document.slug / "index.html"


def render_sitemap(documents: list[Document]) -> str:
    routes = ["/", "/features/", "/docs/"] + [document.route for document in documents]
    entries = "\n".join(f"  <url><loc>{SITE_ORIGIN}{route}</loc></url>" for route in routes)
    return f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n{entries}\n</urlset>\n'


def render_site(documents: list[Document]) -> tuple[list[Document], dict[Path, str]]:
    references = [document for document in documents if document.slug]
    groups = grouped_documents(references)
    ordered = [document for _, category_documents in groups for document in category_documents]
    pages = {OUTPUT / "index.html": render_index(groups)}
    pages |= {output_path(document): render_document(document, groups, ordered) for document in ordered}
    pages[ROOT / "site" / "sitemap.xml"] = render_sitemap(ordered)
    return ordered, pages


def stale_site_paths(pages: dict[Path, str]) -> list[Path]:
    on_disk = {path for path in OUTPUT.rglob("*") if path.is_file()} if OUTPUT.exists() else set()
    expected = set(pages)
    changed = [path for path, text in pages.items() if not path.is_file() or path.read_text(encoding="utf-8") != text]
    return sorted(changed + list(on_disk - expected))


def main() -> None:
    documents = discover_documents()
    root_document = next(document for document in documents if not document.slug)
    ordered, pages = render_site(documents)
    if "--check" in sys.argv[1:]:
        stale = stale_site_paths(pages)
        for path in stale:
            print(f"stale: {path.relative_to(ROOT)}")
        if stale:
            sys.exit("site docs out of date; run python3 scripts/build_site_docs.py")
        print("site docs up to date")
        return
    if OUTPUT.exists():
        shutil.rmtree(OUTPUT)
    for path, text in pages.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    digest = hashlib.sha256("".join(document.source.read_text(encoding="utf-8") for document in documents).encode()).hexdigest()[:12]
    print(f"Generated {len(ordered) + 1} documentation pages from {root_document.source.parent} ({digest})")


if __name__ == "__main__":
    main()
