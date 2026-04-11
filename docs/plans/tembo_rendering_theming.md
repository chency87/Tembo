# Tembo — Rendering & Theming System
## Module 2: Markdown-to-HTML Pipeline and User Theme Customization
**Version:** 1.1.0-Draft · **Parent document:** Tembo SRD v1.0.0-Draft

---

## Table of Contents

1. [Overview](#1-overview)
2. [Performance Budget](#2-performance-budget)
3. [Markdown-to-HTML Pipeline](#3-markdown-to-html-pipeline)
4. [Template Engine: Why MiniJinja](#4-template-engine-why-minijinja)
5. [Template System](#5-template-system)
6. [Theme Architecture](#6-theme-architecture)
7. [Theme Configuration & User Customization](#7-theme-configuration--user-customization)
8. [Built-in Default Theme](#8-built-in-default-theme)
9. [Render Hooks](#9-render-hooks)
10. [Shortcodes](#10-shortcodes)
11. [Design Decisions vs. Hugo](#11-design-decisions-vs-hugo)
12. [Open Design Decisions](#12-open-design-decisions)
13. [Development Roadmap](#13-development-roadmap)
14. [Appendix A — Template Context Reference](#appendix-a--template-context-reference)
15. [Appendix B — Cold Build Time Model](#appendix-b--cold-build-time-model)

---

## 1. Overview

This document specifies how Tembo converts Markdown content into HTML pages and how users can customize the visual appearance of the output site through a theme system. It is a companion to the core SRD and covers Tier 3 — Renderer in depth, with particular attention to where rendering decisions interact with the end-to-end performance budget.

### 1.1 Design Goals

| Goal | Description |
| :--- | :--- |
| **Efficiency** | The entire render layer — Markdown parsing, template execution, and HTML writing — must consume less than 6 seconds of a 30-second cold build. The bottleneck is always I/O, never templates. |
| **Correctness** | Markdown renders to spec-compliant HTML. Wikilinks, backlinks, and entity metadata are available in every template without extra effort from theme authors. |
| **Customizability** | Users can change colors, fonts, and layout through a config file alone. Power users can override individual templates or render hooks without touching the theme. |
| **Composability** | Themes layer cleanly: project overrides beat theme files, which beat built-in defaults. No layer can break another layer's fallback. |
| **Simplicity** | A first-time user with no template knowledge gets a working site from the default theme with zero configuration. |

### 1.2 Scope

This document covers:
- The Markdown parsing and HTML rendering pipeline, including all per-file work done inside the Rayon thread pool.
- The MiniJinja template engine: rationale, startup caching, template types, and lookup order.
- The theme directory layout and how users install or override a theme.
- The `tembo.toml` configuration keys that control rendering and theming.
- Render hooks — per-element HTML override points for links, images, headings, code blocks, and wikilinks.
- Shortcodes — reusable content components embeddable in Markdown.
- A cold build time model showing how the render layer fits into the full pipeline budget.

This document does **not** cover the CSS/JS asset pipeline (deferred to v1.x), full-text search, or the Parquet-backed incremental cache (covered in the core SRD).

---

## 2. Performance Budget

Before describing what the renderer does, we establish what it is allowed to cost. All time estimates assume 100,000 files at an average of 10 KB each on a modern 8-core machine.

### 2.1 Cold Build Budget

| Stage | Owner | Time budget | Parallelism |
| :--- | :--- | :--- | :--- |
| File walk + Blake3 hashing | Tier 1 / Rayon | ~8–12 s | Rayon thread pool |
| Wikilink pre-process + Markdown parse | Tier 3 / Rayon | ~3–5 s | Rayon thread pool (per file) |
| Syntax highlighting | Tier 3 / Rayon | ~2–4 s | Rayon thread pool (per file) |
| Render hook dispatch | Tier 3 / Rayon | < 0.1 s | Cached at startup; no filesystem I/O |
| MiniJinja template rendering | Tier 3 / Rayon | ~0.5 s | Per-file, no shared state |
| Tokio async HTML writes | Tier 3 / Tokio | ~3–5 s | Async I/O, per-page tasks |
| **Total estimate** | | **~17–27 s** | Within 30 s target |

The render layer (hooks + templates + highlighting) accounts for **under 6 seconds** of the total budget. The real bottleneck is always I/O: file reading in Tier 1 and HTML writing in Tier 3.

### 2.2 Critical Efficiency Rules

These rules exist specifically to keep the render layer within its budget. They are requirements, not suggestions:

**Rule R1 — All per-file work runs inside the Rayon thread pool.**
The processing chain for each file — wikilink pre-processing, Markdown parsing, render hook dispatch, syntax highlighting, and MiniJinja rendering — executes as a single Rayon task. No cross-thread coordination occurs until the final `content_html: String` is handed to the Tokio writer.

```
Rayon worker thread (one task per file):
  read file bytes
    → Blake3 hash
    → wikilink pre-process   (reads immutable Arc<EdgeLookup>)
    → pulldown-cmark parse   (event stream, no AST allocation)
    → render hook dispatch   (reads immutable Arc<HookSet>)
    → syntect highlight      (reads immutable Arc<SyntaxSet>)
    → MiniJinja render       (reads immutable Arc<TemplateEnv>)
    → content_html: String   (sent to Tokio writer via channel)
```

**Rule R2 — Template lookup never touches the filesystem during a render.**
The full template lookup order (project → theme → built-in) is resolved **once at build startup** into an immutable `HookSet` and `TemplateEnv`. All Rayon tasks share these via `Arc`. Walking the filesystem on every element of every page would add seconds to the build.

**Rule R3 — Content strings are never held in-memory for all files simultaneously.**
The Rayon → Tokio channel is bounded. The scanner blocks when the writer falls behind. `content_raw` (raw Markdown text) is released after per-file rendering; it is never accumulated in an Arrow buffer across all files.

**Rule R4 — The Wikilink pre-processor is stateless per file.**
It reads from an `Arc<EdgeLookup>` (an immutable hash map of raw_target → resolved_url built once after Phase 2 resolution). It never writes. This makes it safe to run in parallel across all files.

---

## 3. Markdown-to-HTML Pipeline

### 3.1 Parser: pulldown-cmark

Tembo uses [`pulldown-cmark`](https://github.com/pulldown-cmark/pulldown-cmark) as its Markdown parser — a fast, CommonMark-compliant, event-driven Rust library.

**Why pulldown-cmark:**

Benchmarks across Rust Markdown parsers at 100,000 iterations show pulldown-cmark processes the test corpus in **3.785 seconds**; comrak takes **26.623 seconds** — roughly 7× slower. The difference comes from architecture: pulldown-cmark is a pull parser that produces a stream of typed events without allocating a full AST tree. comrak allocates a full AST, which adds memory pressure and GC-like allocation overhead at high file counts. At 100,000 files, this difference is decisive.

| Parser | 100k iterations | Architecture | Notes |
| :--- | :--- | :--- | :--- |
| `pulldown-cmark` | 3.8 s | Event stream, no AST | **Chosen.** SIMD-accelerated on x86-64. |
| `comrak` | 26.6 s | Full AST allocation | 7× slower; richer extension API |
| `md4c` (C) | 1.1 s | Callback-based | Fastest, but C FFI adds complexity |

**pulldown-cmark performance notes:**
- SIMD-accelerated scanners are available on x86-64 via the `simd` feature flag — enable in production builds.
- Always write to a buffered target (`String` or `Vec<u8>`), never directly to a file handle. The parser produces many small writes; unbuffered I/O degrades performance significantly.

**Extensions enabled by default** (all configurable in `tembo.toml [markup]`):

| Extension | Token | Default |
| :--- | :--- | :--- |
| GFM pipe tables | `\| col \|` | `true` |
| Footnotes | `[^1]` | `true` |
| Strikethrough | `~~text~~` | `true` |
| Task lists | `- [x]` | `true` |
| Heading attributes | `## Title {#id .class}` | `true` |
| Smart punctuation | `"quotes"`, `--` em-dash | `false` |

### 3.2 Wikilink Pre-processor

Standard Markdown parsers have no concept of `[[Wikilinks]]`. Tembo handles this with a **pre-processing pass** that runs before the Markdown parser, inside the same Rayon task.

#### Input data requirements

The pre-processor requires the `edges` table to be fully resolved before any rendering begins. This means rendering cannot start until Phase 2 (Relational Resolver) is complete. The resolved edges are materialized into an `Arc<EdgeLookup>` — an immutable hash map shared across all Rayon render tasks:

```rust
/// Built once after Phase 2 resolution. Immutable for the entire build.
/// Shared across all Rayon render tasks via Arc.
pub struct EdgeLookup {
    /// Maps raw_target (e.g. "Note") → resolved URL (e.g. "../notes/note/")
    /// For ambiguous targets: uses the resolved policy (shortest path, nearest ancestor, etc.)
    /// For broken targets: maps to None
    resolved: HashMap<String, Option<String>>,

    /// Maps raw_target → target page title (for hover tooltips)
    titles: HashMap<String, String>,
}
```

#### Pre-processing logic

```
Raw .md text (e.g. "See [[Note]] and [[Alias|Custom Text]] for details.")
    │
    ▼
Regex scan for [[Target]] and [[Target|Display Text]] patterns
    │
    ├─ Target found in EdgeLookup.resolved (Some(url)):
    │    [[Note]]              → [Note](../notes/note/)
    │    [[Note|Custom Text]]  → [Custom Text](../notes/note/)
    │
    ├─ Target found, but None (broken link):
    │    [[Broken]]  → stored as a sentinel token for wikilink render hook
    │                  default: <span class="tembo-broken-link">Broken</span>
    │
    └─ Target not in EdgeLookup (should not happen post-Phase-2):
         treated as broken link; logged as BuildDiagnostic warning
    │
    ▼
Preprocessed Markdown (standard CommonMark — no [[]] syntax remains)
    │
    ▼
pulldown-cmark parser
```

**Why pre-process rather than intercept the parser event stream?**
pulldown-cmark does not expose an extension point for custom syntax. Post-processing the event stream to detect wikilink-like text runs is fragile — the parser may split `[[Note]]` across multiple `Text` events at word boundaries. String-level pre-processing before parsing is simpler, faster, and more reliable. The cost is one extra scan over the raw file bytes, which is negligible compared to parsing.

### 3.3 Syntax Highlighting

Code blocks are highlighted using [`syntect`](https://github.com/trishume/syntect) — a Rust library using Sublime Text `.tmTheme` and `.sublime-syntax` files.

**Integration point:** Syntax highlighting happens inside the render hook dispatcher (§9), not as a separate pipeline stage. When the pulldown-cmark event stream produces a fenced code block, the `codeblock` render hook template receives a `highlighted_html: Option<String>` field pre-populated by syntect. If the language is unknown, the field is `None` and the template falls back to plain `<code>` output.

**Configuration:**

```toml
# tembo.toml
[markup.highlight]
theme       = "base16-ocean.dark"  # any bundled syntect theme, or a .tmTheme file in theme/syntax/
css_classes = false                # true = CSS classes + one highlight.css; false = inline styles
line_numbers = false               # adds line number gutter when true
```

**Performance note:** With `css_classes = false`, syntect emits many `<span>` elements with inline styles, which inflates HTML file size for code-heavy vaults. Setting `css_classes = true` and shipping a single `highlight.css` produces smaller HTML and is faster to write to disk. Recommended for vaults with significant code content.

### 3.4 Full Per-File Processing Chain

This is the complete ordered sequence of operations that runs inside a single Rayon task for each file:

```
 INPUT: file path, raw bytes (from Tier 1 ScanRecord)
 SHARED (read-only Arc): EdgeLookup, HookSet, TemplateEnv, SyntaxSet

 Step 1 │ Blake3 hash
        │ Compare against Parquet cache. If unchanged: load
        │ cached content_html and skip to Step 7.
        │
 Step 2 │ Wikilink pre-processor
        │ Scan raw bytes for [[...]] patterns.
        │ Substitute using EdgeLookup → preprocessed_md: String
        │
 Step 3 │ pulldown-cmark parse
        │ Feed preprocessed_md into parser with configured extensions.
        │ Produces an event iterator (lazy, no full AST).
        │
 Step 4 │ Render hook dispatch
        │ Walk event iterator. For each interceptable element
        │ (link, image, heading, codeblock, wikilink sentinel),
        │ check HookSet for a compiled template.
        │ If found: render element via MiniJinja template.
        │ If not found: emit default HTML for that event.
        │
 Step 5 │ syntect highlight
        │ Called from within the codeblock render hook.
        │ Returns highlighted_html: Option<String> into hook context.
        │
 Step 6 │ Assemble content_html: String
        │ Concatenate all rendered event outputs into a single
        │ buffered String. Never write to disk at this step.
        │
 Step 7 │ MiniJinja page template render
        │ Populate PageContext with content_html + graph data
        │ from pre-resolved SQL views.
        │ Execute the page template from TemplateEnv.
        │ Produces final_html: String.
        │
 Step 8 │ Send to Tokio writer
        │ Push (output_path, final_html) into bounded channel.
        │ Rayon task ends. Memory for this file is released.

 OUTPUT: (output_path: PathBuf, final_html: String) in Tokio channel
```

### 3.5 Tokio Write Phase

The Tokio runtime receives `(output_path, final_html)` pairs from the channel and writes them asynchronously. Each write is an independent `tokio::fs::write` call — no shared state, no locks. HTML is streamed to disk as each page completes rather than buffered in memory first.

```
Tokio async writer task:
  loop:
    receive (path, html) from channel
    tokio::fs::write(path, html).await
    update build progress counter
  until channel closed
```

---

## 4. Template Engine: Why MiniJinja

This is the most consequential single decision in the rendering design. It is resolved here, not left as an open question.

### 4.1 The Decision: MiniJinja over Rinja

**Rinja** (formerly Askama) compiles Jinja2 templates into Rust source code at build time. Rendering is extremely fast (~920 ns per template) because it is literally compiled Rust. But this creates a fundamental problem for Tembo: **user theme templates must be baked into the Tembo binary at compile time**. A user cannot change a theme template without recompiling Tembo from source. There is no `tembo serve` hot-reload. External theme packages are impossible without recompilation. This breaks the entire theming use case.

**MiniJinja** is a runtime Jinja2 engine. Templates are loaded from files at startup, compiled into an in-memory bytecode representation, and executed at render time. This is what enables user-editable themes, `tembo serve` hot-reload, and external theme distribution.

The render-time cost of this choice:

| Engine | Render time/page | 100k pages total | Template loading |
| :--- | :--- | :--- | :--- |
| Rinja | ~920 ns | ~92 ms | Compile-time (baked in) |
| MiniJinja | ~4.5 µs | ~450 ms | Runtime from files |
| Tera | ~7.0 µs | ~700 ms | Runtime from files |
| Handlebars | ~5.8 µs | ~580 ms | Runtime from files |

MiniJinja adds ~358 ms compared to Rinja over a 100k-page cold build. Against a 30-second budget, this is 1.2%. The flexibility is worth the cost by an enormous margin. MiniJinja is also the fastest runtime template engine in the Rust ecosystem by a significant margin over Tera and Handlebars.

### 4.2 MiniJinja Startup Pattern

Templates are loaded and compiled **once at build startup**, not per page. The compiled `Environment` is wrapped in an `Arc` and shared read-only across all Rayon tasks:

```rust
use minijinja::{Environment, path_loader};

pub fn build_template_env(lookup: &TemplateLookup) -> Arc<Environment<'static>> {
    let mut env = Environment::new();

    // Resolved lookup order: project > theme > built-in
    // See §5.3 for full lookup algorithm
    for (name, source) in lookup.resolved_templates() {
        env.add_template_owned(name, source).expect("template syntax error at startup");
    }

    // Register custom filters available in all templates
    env.add_filter("safe_url", filters::safe_url);
    env.add_filter("truncate", filters::truncate);
    env.add_filter("date_fmt", filters::date_fmt);

    Arc::new(env)
}
```

**Startup time:** MiniJinja compiles templates at ~4.4 µs each. A theme with 20 templates compiles in under 0.1 ms. This is not measurable against the build budget.

**Template syntax errors** are caught at startup — before any file is processed — and reported as build errors with file name and line number. The build aborts immediately rather than failing mid-render on the 50,000th page.

### 4.3 Hot-reload in `tembo serve`

For the `tembo serve` watch mode, Tembo uses `minijinja-autoreload`:

```rust
use minijinja_autoreload::AutoReloader;

let reloader = AutoReloader::new(|notifier, _state| {
    let mut env = Environment::new();
    notifier.watch_path(".tembo/layouts", true);
    notifier.watch_path(".tembo/themes", true);
    // reload templates when watched paths change
    Ok(env)
});
```

Template changes take effect on the next page render without rebuilding the Tembo binary. Content changes trigger the incremental rebuild pipeline as normal.

---

## 5. Template System

### 5.1 Template Context

Every template receives a `PageContext` struct populated from the Tier 2 query engine results. All fields are available in every template — theme authors do not write SQL.

```rust
pub struct PageContext {
    // Core page data
    pub path: String,
    pub title: String,
    pub entity_type: EntityType,       // Note | Entity | Model | Asset
    pub date: Option<NaiveDate>,
    pub tags: Vec<String>,
    pub metadata: HashMap<String, String>,  // non-standard frontmatter

    // Rendered content (assembled by per-file chain, Step 6)
    pub content_html: String,

    // Graph data (from pre-resolved SQL views)
    pub backlinks: Vec<LinkRef>,
    pub outbound_links: Vec<LinkRef>,
    pub broken_links: Vec<BrokenRef>,

    // Site-wide (shared Arc, zero copy)
    pub site: Arc<SiteContext>,
}

pub struct SiteContext {
    pub title: String,
    pub base_url: String,
    pub params: toml::Value,     // merged [params]: built-in → theme → user
    pub nav: Vec<NavItem>,       // navigation tree from SQL view
}
```

### 5.2 Template Types

Five template types handle all page kinds. Template selection follows the lookup order in §5.3.

| Template file | Page kind | Description |
| :--- | :--- | :--- |
| `baseof.html` | All | Outer HTML skeleton: `<html>`, `<head>`, `<body>`, header, footer. Defines named `{% block %}` slots filled by page templates. |
| `page.html` | Single page | A content page (`Note`, `Entity`, or `Model` node). The most-used template. |
| `home.html` | Site root | The vault's root `index.html`. |
| `section.html` | Directory listing | Listing page for a vault subdirectory. |
| `taxonomy.html` | Tag/taxonomy | Listing of all pages matching a tag or taxonomy value. |

#### Base template and block inheritance

```html
{# baseof.html — defines the outer skeleton #}
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>{{ page.title }} — {{ site.title }}</title>
  {% include "_partials/head_meta.html" %}
  {% include "_partials/css_vars.html" %}
  {% block head_extra %}{% endblock %}
</head>
<body>
  {% include "_partials/header.html" %}
  <main>
    {% block main %}{% endblock %}
  </main>
  {% include "_partials/footer.html" %}
</body>
</html>
```

```html
{# page.html — fills the main block #}
{% extends "baseof.html" %}

{% block main %}
<article>
  <h1>{{ page.title }}</h1>

  {% if page.tags %}
    {% include "_partials/tag_list.html" %}
  {% endif %}

  <div class="tembo-content">{{ page.content_html|safe }}</div>

  {% if page.backlinks %}
    {% include "_partials/backlinks.html" %}
  {% endif %}
</article>
{% endblock %}
```

### 5.3 Template Lookup Order

When Tembo selects a template, it searches three layers in order from most specific to least specific, stopping at the first match. This is resolved once at startup into the `TemplateEnv` (Rule R2).

```
Layer 1 — Project overrides (.tembo/layouts/)
  Checked first. Files here override anything in the theme or built-in defaults.
  Allows surgical customization without forking the theme.

  Search path for a Note page at notes/rust/ownership.md:
    .tembo/layouts/notes/rust/page.html    ← most specific: per-path
    .tembo/layouts/notes/page.html         ← per-section
    .tembo/layouts/page.html               ← project-wide page template

Layer 2 — Active theme (.tembo/themes/<name>/layouts/)
  Checked if no project override matched.

    .tembo/themes/<name>/layouts/notes/page.html
    .tembo/themes/<name>/layouts/page.html

Layer 3 — Built-in defaults (embedded in Tembo binary)
  Always present. Every template type has a built-in fallback.

    <built-in>/layouts/page.html
    <built-in>/layouts/baseof.html    ← absolute fallback; always resolves
```

A missing template never causes a build error — the lookup always reaches the built-in `baseof.html`.

**Entity-type routing:** If a directory named after the entity type exists in any layout layer, it is checked before the generic template. `entity_type = Entity` checks `entity/page.html` before `page.html`; `entity_type = Model` checks `model/page.html` before `page.html`. This allows distinct layouts per node type without frontmatter configuration.

### 5.4 Partials

Partials are reusable template fragments stored in `_partials/` within any layouts directory. They follow the same three-layer lookup order. A partial in `.tembo/layouts/_partials/` overrides the same-named partial in the theme.

```
_partials/
├── header.html        navigation bar
├── footer.html        site footer
├── head_meta.html     <meta> tags, Open Graph, canonical URL
├── css_vars.html      injects CSS custom properties from [params]
├── backlinks.html     backlink list component
└── tag_list.html      tag badge row
```

---

## 6. Theme Architecture

### 6.1 Theme Directory Layout

A Tembo theme is a self-contained directory inside `.tembo/themes/<theme-name>/`.

```
.tembo/
└── themes/
    └── my-theme/
        ├── theme.toml                ← metadata and default params (required)
        ├── layouts/
        │   ├── baseof.html
        │   ├── home.html
        │   ├── page.html
        │   ├── section.html
        │   ├── taxonomy.html
        │   ├── _partials/
        │   │   ├── header.html
        │   │   ├── footer.html
        │   │   ├── head_meta.html
        │   │   ├── css_vars.html
        │   │   ├── backlinks.html
        │   │   └── tag_list.html
        │   ├── _markup/              ← render hooks (§9)
        │   │   ├── link.html
        │   │   ├── image.html
        │   │   ├── heading.html
        │   │   ├── codeblock.html
        │   │   └── wikilink.html
        │   └── _shortcodes/          ← shortcodes (§10)
        │       ├── callout.html
        │       ├── figure.html
        │       └── details.html
        ├── static/
        │   ├── css/
        │   │   ├── main.css
        │   │   └── highlight.css     ← only needed if css_classes = true
        │   └── js/
        │       └── tembo.js
        └── syntax/
            └── my-palette.tmTheme    ← optional custom syntect theme
```

### 6.2 theme.toml — Theme Metadata and Default Params

Every theme must include `theme.toml`. It declares the theme's identity and the **default values for every parameter the theme reads from `[params]`**. Every parameter a theme template accesses via `site.params.*` must be declared here with a default. This contract means themes never panic on missing params.

```toml
# theme.toml

[theme]
name        = "my-theme"
version     = "1.0.0"
description = "A clean theme for Tembo knowledge sites."
author      = "Jane Smith"
license     = "MIT"
min_tembo   = "1.0.0"

[params]
# Declare ALL params this theme reads, with defaults.
# Users override these in tembo.toml [params].
accent_color     = "#0F7B6C"
background       = "#FFFFFF"
text_color       = "#1B2A3B"
font_body        = "Georgia, serif"
font_mono        = "'Courier New', monospace"
font_size_base   = "16px"
max_content_width = "72ch"
show_backlinks   = true
show_tags        = true
show_date        = true
nav_position     = "top"          # "top" | "left" | "none"
code_theme       = "base16-ocean.dark"
```

### 6.3 Overriding a Theme Without Forking It

Users never need to edit theme files directly. Any file can be overridden by placing a same-named file in `.tembo/layouts/`:

```
.tembo/
├── tembo.toml                        ← [params] overrides
└── layouts/
    ├── _partials/
    │   └── footer.html               ← overrides theme footer only
    └── _markup/
        └── image.html                ← overrides image render hook only
```

This pattern is the same as Hugo's: project files shadow theme files without touching the theme directory. The theme can be updated (e.g., via git pull) without losing user customizations.

---

## 7. Theme Configuration & User Customization

### 7.1 tembo.toml — The User Configuration File

`tembo.toml` lives at the vault root. Tembo merges configuration in three layers: **built-in defaults → theme defaults (`theme.toml [params]`) → user values (`tembo.toml [params]`)**. User values always win.

```toml
# tembo.toml — annotated complete example

[site]
title    = "My Knowledge Garden"
base_url = "https://example.com"
language = "en"

[theme]
name = "default"      # "default" for built-in, or name of dir in .tembo/themes/

[params]
# Override any param declared in theme.toml [params].
# Unspecified params fall back to theme defaults.
accent_color      = "#1B3A5C"
font_body         = "'Crimson Pro', Georgia, serif"
show_backlinks    = true
show_tags         = true
nav_position      = "left"
code_theme        = "Solarized (light)"

[markup]
tables            = true
footnotes         = true
strikethrough     = true
task_lists        = true
heading_attrs     = true
smart_punctuation = false

[markup.highlight]
theme             = "base16-ocean.dark"
css_classes       = false
line_numbers      = false

[build]
output_dir        = "public"
strict            = false     # true: broken links are fatal
```

### 7.2 Three Levels of Customization

Users should use the least-powerful level that satisfies their need.

#### Level 1 — Config only (edit `tembo.toml [params]`)

Covers: colors, fonts, feature toggles, layout position, syntax highlight theme. No template knowledge required.

```toml
[params]
accent_color = "#B45309"
font_body    = "Palatino, serif"
show_date    = false
nav_position = "left"
```

#### Level 2 — Partial override (one component)

Create a file in `.tembo/layouts/_partials/` with the same name as any theme partial. Only that component changes.

```html
{# .tembo/layouts/_partials/footer.html #}
<footer class="tembo-footer">
  <p>© {{ site.title }} · Built with Tembo</p>
</footer>
```

#### Level 3 — Full template override

Create a file in `.tembo/layouts/` matching a template type. The local template completely replaces the theme's for that page kind.

```html
{# .tembo/layouts/entity/page.html — custom Entity page layout #}
{% extends "baseof.html" %}

{% block main %}
<article class="entity-card">
  <h1>{{ page.title }}</h1>
  <div class="entity-meta">
    {% for tag in page.tags %}
      <span class="tag">{{ tag }}</span>
    {% endfor %}
  </div>
  <div class="entity-body">{{ page.content_html|safe }}</div>
  <aside class="entity-graph">
    <h3>Links to this page</h3>
    {% for link in page.backlinks %}
      <a href="{{ link.url }}">← {{ link.title }}</a>
    {% endfor %}
    <h3>Links from this page</h3>
    {% for link in page.outbound_links %}
      <a href="{{ link.url }}">{{ link.title }} →</a>
    {% endfor %}
  </aside>
</article>
{% endblock %}
```

### 7.3 CSS Custom Properties — The Config-to-CSS Bridge

Themes must not hardcode colors or fonts. Instead, the `css_vars.html` partial renders CSS custom properties from the merged `[params]` values. This runs once per page inside the `<head>`:

```html
{# _partials/css_vars.html #}
<style>
  :root {
    --tembo-accent:     {{ site.params.accent_color }};
    --tembo-bg:         {{ site.params.background }};
    --tembo-text:       {{ site.params.text_color }};
    --tembo-font-body:  {{ site.params.font_body }};
    --tembo-font-mono:  {{ site.params.font_mono }};
    --tembo-font-size:  {{ site.params.font_size_base }};
    --tembo-max-width:  {{ site.params.max_content_width }};
  }
</style>
```

The main `main.css` uses only these variables:

```css
body {
  background:   var(--tembo-bg);
  color:        var(--tembo-text);
  font-family:  var(--tembo-font-body);
  font-size:    var(--tembo-font-size);
  max-width:    var(--tembo-max-width);
}
a       { color: var(--tembo-accent); }
code    { font-family: var(--tembo-font-mono); }
```

**Why this approach vs. generating a static `vars.css` file:**
The inline `<style>` block is simpler to implement (no separate file-write step), avoids an extra HTTP request, and is generated per-page by the same Rinja render pass. For a static site without a CDN caching layer, the difference is negligible. The `<style>` block is typically 10–15 lines and adds under 400 bytes per page.

---

## 8. Built-in Default Theme

Tembo ships a built-in default theme compiled into the binary as embedded static files. It is used when `theme.name = "default"`. A new vault produces a complete, readable site with zero configuration.

### 8.1 Design Principles

- **Readable first.** Fluid layout; 60–75ch line length on desktop; full-width on mobile.
- **Graph-aware by default.** Backlinks section on every page that has inbound links. Broken wikilinks visually marked.
- **Zero external dependencies.** No CDN calls. No web fonts. No JavaScript frameworks. Ships one CSS file and one minimal JS file for nav toggle.
- **Dark mode via `prefers-color-scheme`.** CSS custom properties make the dark palette a one-block `@media` override in `main.css`.

### 8.2 Default Theme Parameters

All overridable in `tembo.toml [params]`:

| Parameter | Default | Description |
| :--- | :--- | :--- |
| `accent_color` | `#0F7B6C` | Links, heading accents. |
| `background` | `#FFFFFF` | Page background. |
| `text_color` | `#1B2A3B` | Body text. |
| `font_body` | `Georgia, serif` | Body font stack. |
| `font_mono` | `'Courier New', monospace` | Code font stack. |
| `font_size_base` | `16px` | Root font size. |
| `max_content_width` | `72ch` | Maximum line width. |
| `show_backlinks` | `true` | Show backlinks section. |
| `show_tags` | `true` | Show tag badges. |
| `show_date` | `true` | Show publication date. |
| `nav_position` | `"top"` | `"top"` or `"left"`. |
| `code_theme` | `"base16-ocean.dark"` | syntect theme name. |

---

## 9. Render Hooks

Render hooks override how specific Markdown elements are converted to HTML. They replace only the HTML for one element type — a link, image, heading, code block, or wikilink — without touching the page template.

### 9.1 The HookSet — Startup Cache

Render hooks are resolved **once at build startup** using the same three-layer lookup as page templates. The result is an immutable `HookSet` shared across all Rayon tasks via `Arc`. No filesystem lookup occurs during rendering.

```rust
/// Resolved once at startup. Immutable for the entire build.
/// Arc<HookSet> is shared read-only across all Rayon render tasks.
pub struct HookSet {
    pub link:      Option<minijinja::Template<'static>>,
    pub image:     Option<minijinja::Template<'static>>,
    pub heading:   Option<minijinja::Template<'static>>,
    pub codeblock: Option<minijinja::Template<'static>>,
    pub wikilink:  Option<minijinja::Template<'static>>,
}

impl HookSet {
    pub fn resolve(lookup: &TemplateLookup) -> Self {
        HookSet {
            link:      lookup.find("_markup/link.html"),
            image:     lookup.find("_markup/image.html"),
            heading:   lookup.find("_markup/heading.html"),
            codeblock: lookup.find("_markup/codeblock.html"),
            wikilink:  lookup.find("_markup/wikilink.html"),
        }
    }
}
```

During the render of each page's event stream, the dispatcher performs a single `Option::is_some()` check per element type:

```rust
match event {
    Event::Start(Tag::Link { dest, title, .. }) => {
        if let Some(tmpl) = &hook_set.link {
            // render via MiniJinja template
        } else {
            // emit default <a href="..."> HTML
        }
    }
    // ...
}
```

### 9.2 Hook Locations and Lookup

Render hooks live in `_markup/` directories:

```
Lookup order (resolved at startup):
  1. .tembo/layouts/<section>/_markup/<hook>.html   ← section-specific
  2. .tembo/layouts/_markup/<hook>.html             ← project-wide
  3. .tembo/themes/<n>/layouts/_markup/<hook>.html  ← theme hook
  4. <built-in>/layouts/_markup/<hook>.html         ← built-in default
  5. None → Rust fallback HTML in event dispatcher  ← hard default
```

### 9.3 Render Hook Contexts

Each hook template receives a typed context. The fields are documented here for theme authors.

#### `_markup/link.html`

| Field | Type | Description |
| :--- | :--- | :--- |
| `destination` | `string` | Link URL. |
| `title` | `string\|null` | Link title attribute. |
| `text` | `string` | Link display text (rendered HTML). |
| `is_external` | `bool` | `true` if destination starts with `http://` or `https://`. |

```html
{# _markup/link.html — adds rel="noopener" to external links #}
<a href="{{ destination }}"
   {% if title %}title="{{ title }}"{% endif %}
   {% if is_external %}rel="external noopener" target="_blank"{% endif %}>
  {{ text|safe }}
</a>
```

#### `_markup/image.html`

| Field | Type | Description |
| :--- | :--- | :--- |
| `destination` | `string` | Image URL or resolved asset path. |
| `alt` | `string` | Alt text. |
| `title` | `string\|null` | Image title. |
| `width` | `int\|null` | Pixel width from `assets` table. `null` for external images. |
| `height` | `int\|null` | Pixel height from `assets` table. `null` for external images. |
| `is_standalone` | `bool` | `true` if not inline with surrounding text. |

```html
{# _markup/image.html — prevents layout shift by injecting known dimensions #}
<img
  src="{{ destination }}"
  alt="{{ alt }}"
  {% if title %}title="{{ title }}"{% endif %}
  {% if width %}width="{{ width }}"{% endif %}
  {% if height %}height="{{ height }}"{% endif %}
  loading="lazy"
>
```

#### `_markup/heading.html`

| Field | Type | Description |
| :--- | :--- | :--- |
| `level` | `int` | Heading level 1–6. |
| `text` | `string` | Heading text (rendered HTML). |
| `anchor` | `string` | Auto-generated or user-specified anchor ID. |
| `classes` | `[string]` | CSS classes from `{.class}` attribute syntax. |

```html
{# _markup/heading.html — adds anchor links to every heading #}
<h{{ level }} id="{{ anchor }}"{% if classes %} class="{{ classes|join(' ') }}"{% endif %}>
  {{ text|safe }}
  <a class="tembo-anchor" href="#{{ anchor }}" aria-hidden="true">#</a>
</h{{ level }}>
```

#### `_markup/codeblock.html`

| Field | Type | Description |
| :--- | :--- | :--- |
| `language` | `string\|null` | Language from the fence (e.g. `rust`, `python`). |
| `inner` | `string` | Raw code text. |
| `highlighted_html` | `string\|null` | Pre-rendered syntect output. `null` if language unknown. |
| `ordinal` | `int` | Zero-based index of this code block on the page. |

```html
{# _markup/codeblock.html #}
<div class="tembo-codeblock"{% if language %} data-lang="{{ language }}"{% endif %}>
  {% if language %}
    <span class="tembo-lang-badge">{{ language }}</span>
  {% endif %}
  <pre><code>{% if highlighted_html %}{{ highlighted_html|safe }}{% else %}{{ inner }}{% endif %}</code></pre>
</div>
```

#### `_markup/wikilink.html` (Tembo-specific)

| Field | Type | Description |
| :--- | :--- | :--- |
| `raw_target` | `string` | Original link target, e.g. `Note` from `[[Note]]`. |
| `display_text` | `string` | Display text; equals `raw_target` unless `[[Target\|Custom]]` was used. |
| `resolved_url` | `string\|null` | Resolved URL. `null` if broken. |
| `target_title` | `string\|null` | Title of target page from `nodes.title`. |
| `is_broken` | `bool` | `true` when `resolved_url` is `null`. |

```html
{# _markup/wikilink.html #}
{% if is_broken %}
  <span class="tembo-broken-link" title="Unresolved: {{ raw_target }}">
    {{ display_text }}
  </span>
{% else %}
  <a href="{{ resolved_url }}" class="tembo-wikilink"
     {% if target_title %}title="{{ target_title }}"{% endif %}>
    {{ display_text }}
  </a>
{% endif %}
```

---

## 10. Shortcodes

Shortcodes are reusable content macros embedded in Markdown. They allow rich HTML components — callouts, figures, entity cards — without requiring authors to write raw HTML.

### 10.1 Syntax

Tembo uses `[[sc: name param="value" /]]` as its shortcode delimiter, distinct from both Wikilink `[[...]]` syntax (which requires a `:` prefix for shortcodes) and MiniJinja template syntax (`{{ }}`, `{% %}`):

```markdown
Inline shortcode (no inner content):
[[sc: figure src="diagram.png" alt="System diagram" caption="Figure 1" /]]

Block shortcode (with inner content processed as Markdown):
[[sc: callout type="warning" ]]
This is a **warning**. Inner content is parsed as Markdown first.
[[sc: /callout ]]
```

This delimiter design avoids three-way conflicts:
- `[[Note]]` — Wikilink (no colon, no `sc:` prefix)
- `[[sc: name /]]` — Shortcode (has `sc:` prefix)
- `{{ variable }}` — MiniJinja template (only in `.html` template files, never in `.md` files)

### 10.2 Shortcode Templates

Shortcodes are MiniJinja templates in `_shortcodes/` directories, following the same three-layer lookup. They receive a `ShortcodeContext`:

```rust
pub struct ShortcodeContext {
    pub params: HashMap<String, String>,
    pub inner: Option<String>,           // rendered Markdown, if block shortcode
    pub page: Arc<PageContext>,
}
```

```html
{# _shortcodes/callout.html #}
{% set type = params.type | default("info") %}
<div class="tembo-callout tembo-callout--{{ type }}" role="note">
  <div class="tembo-callout__body">{{ inner|safe }}</div>
</div>
```

### 10.3 Built-in Shortcodes

| Shortcode | Description | Key params |
| :--- | :--- | :--- |
| `callout` | Styled notice block | `type`: `info`, `warning`, `danger`, `success` |
| `figure` | Image with caption | `src`, `alt`, `caption`, `width` |
| `details` | Collapsible block | `summary` |
| `backlinks` | Render backlink list inline | — |
| `entity-card` | Compact card for a linked entity | `target` (wikilink target) |

### 10.4 Efficiency Note

Shortcode templates are compiled into the `TemplateEnv` at startup alongside page templates (Rule R2). Shortcode expansion runs during the Wikilink pre-processor phase, **before** the Markdown parser. The inner content of block shortcodes is a recursive Markdown parse call on the inner string — this is safe because shortcodes cannot be nested.

---

## 11. Design Decisions vs. Hugo

### 11.1 What Tembo Adopts from Hugo

| Hugo concept | Tembo equivalent | Notes |
| :--- | :--- | :--- |
| `baseof.html` + `block` inheritance | `baseof.html` + `{% block %}`/`{% extends %}` | Same mental model; MiniJinja syntax. |
| Layered lookup: project > theme > default | Same three-layer lookup (§5.3) | The cornerstone of Hugo's flexibility. Direct adoption. |
| Render hooks in `_markup/` | `_markup/` with `HookSet` cache (§9) | Extended with `wikilink.html`. |
| Shortcodes in `_shortcodes/` | `_shortcodes/` directory | Adopted; different delimiter syntax. |
| Partials in `_partials/` | `_partials/` directory | Direct adoption. |
| `[params]` in config, `site.params` in templates | Same pattern in `tembo.toml` | Direct adoption. |
| `theme.toml` with default params | `theme.toml [params]` required contract | Solves Hugo's lack of standard theme defaults. |
| Archetype scaffold | `tembo new --type <entity\|model\|note>` | Adopted in core SRD Phase 3. |
| Streaming writes (million-page release) | Per-page Tokio `fs::write` streaming | Hugo's key v2024 architectural improvement. |

### 11.2 Where Tembo Diverges from Hugo

| Hugo approach | Tembo decision | Rationale |
| :--- | :--- | :--- |
| Go `html/template` | MiniJinja (Jinja2-style, runtime) | Go templates are not embeddable in Rust. MiniJinja enables external themes, hot-reload, and familiar Jinja2 syntax. |
| Goldmark Markdown parser | `pulldown-cmark` | Same language (Rust), 7× faster than comrak. Event-driven, no AST allocation at 100k scale. |
| Wikilinks via shortcodes | First-class `[[Wikilink]]` pre-processor | The Tembo graph depends on wikilink resolution. This cannot be optional. |
| CSS/Sass/PostCSS asset pipeline | CSS custom properties bridge; no pipeline in v1.0 | Hugo's pipeline is powerful but complex. CSS variables cover 90% of user customization needs without tooling. Deferred to v1.x. |
| Compile-time templates (Askama-style) | Runtime templates (MiniJinja) | Compile-time templates cannot be loaded from user files. External themes and hot-reload require a runtime engine. The ~360 ms cost at 100k pages is acceptable. |
| Multilingual support | Single language in v1.0 | Out of scope. Can be added in v1.x by adding `language` to `nodes` and language-specific template routing. |

---

## 12. Open Design Decisions

| Decision | Description | Status |
| :--- | :--- | :--- |
| **`css_vars.html` injection vs. static `vars.css`** | Inline `<style>` block per page (current design) vs. writing a single `vars.css` file at build start and linking it. The static file is more cache-friendly on repeat visits; the inline approach is simpler. Decision affects the Tier 3 write phase design. | 🟡 Decide before Phase 3 |
| **Theme distribution format** | Should themes be installable via `tembo theme install <git-url>`? Requires a convention for Git-based theme packages and a `theme.lock` file for reproducibility. | 🔵 v1.x roadmap |
| **Shortcode delimiter finalization** | The `[[sc: name /]]` syntax avoids all three-way conflicts. Needs user testing before Phase 2 to confirm author ergonomics. Alternative: `::name param="value"::` (RST-like). | 🟡 Confirm before Phase 2 |
| **Entity-type template routing** | Confirmed: `entity_type = Entity` checks `entity/page.html` before `page.html` in all lookup layers. Needs to be implemented in the startup lookup resolver. | 🟡 Implement in Phase 3 |
| **RSS output** | Sitemap generated by default (Phase 3). RSS feed deferred to v1.x. | 🔵 v1.x roadmap |
| **Math rendering** | `pulldown-cmark` passthrough extension can preserve `$...$` and `$$...$$` for MathJax/KaTeX client-side rendering. Needs a passthrough render hook and a conditional KaTeX stylesheet. Opt-in via `[markup] math = true`. | 🔵 v1.x roadmap |

---

## 13. Development Roadmap

These tasks are additions and refinements to the Phase 1–3 roadmap from the core SRD.

### Phase 1 Additions — Parser Infrastructure

- [ ] Integrate `pulldown-cmark` with extension flags wired to `tembo.toml [markup]`; enable SIMD feature on x86-64.
- [ ] Build the `EdgeLookup` struct; define the interface contract with Phase 2 resolution output.
- [ ] Integrate `syntect` with configurable theme selection; benchmark `css_classes = true` vs `false` for output size.
- [ ] Implement shortcode pre-processor; finalize `[[sc: name /]]` delimiter syntax.

### Phase 2 Additions — Hook Dispatcher and HookSet

- [ ] Implement render hook dispatcher inside the pulldown-cmark event stream consumer.
- [ ] Implement `HookSet::resolve()` startup function with three-layer lookup.
- [ ] Define all five render hook context structs (`LinkHookCtx`, `ImageHookCtx`, etc.).
- [ ] Implement `wikilink.html` hook with `is_broken` / `resolved_url` context population.

### Phase 3 — Template Engine and Theme System

- [ ] Integrate MiniJinja; implement `build_template_env()` startup function with three-layer template resolution.
- [ ] Implement `{% extends %}` / `{% block %}` base template inheritance.
- [ ] Implement partial include resolution with lookup-order fallback.
- [ ] Implement entity-type template routing (`entity/page.html` before `page.html`).
- [ ] Implement `[params]` three-layer merge: built-in → `theme.toml [params]` → `tembo.toml [params]`.
- [ ] Implement `css_vars.html` CSS custom property injection.
- [ ] Build and embed the built-in default theme into the Tembo binary.
- [ ] Implement `tembo serve` with `minijinja-autoreload` for template hot-reload.
- [ ] Generate `sitemap.xml` from the `nodes` table.
- [ ] Write theme author documentation: template context reference, render hook fields, params contract.
- [ ] Performance regression suite: cold build ≤ 30 s, render layer ≤ 6 s, hot build ≤ 500 ms.

---

## Appendix A — Template Context Reference

Quick reference for theme and template authors. All fields are available in every template.

### `page` — PageContext

```
page.path              string        relative vault path
page.title             string        page title
page.entity_type       string        "Note" | "Entity" | "Model" | "Asset"
page.date              date|null     publication date (ISO 8601)
page.tags              [string]      tag list
page.metadata          {string:string}  non-standard frontmatter
page.content_html      string        rendered HTML body  →  use |safe filter
page.backlinks         [LinkRef]     pages linking to this page
page.outbound_links    [LinkRef]     pages this page links to
page.broken_links      [BrokenRef]   unresolved [[wikilinks]] on this page
```

### `link` — LinkRef

```
link.url               string        resolved URL
link.title             string        title of the target page
link.path              string        vault path of the target
link.entity_type       string        entity_type of the target
```

### `broken` — BrokenRef

```
broken.raw_target      string        original [[wikilink]] text
broken.source_path     string        page containing the broken link
```

### `site` — SiteContext

```
site.title             string        from tembo.toml [site].title
site.base_url          string        from tembo.toml [site].base_url
site.params            object        merged params (theme defaults + user)
site.nav               [NavItem]     navigation tree from SQL view
```

### `nav` — NavItem

```
nav.title              string        display title
nav.url                string        relative URL
nav.children           [NavItem]     nested items
nav.is_current         bool          true if this matches the current page
```

---

## Appendix B — Cold Build Time Model

This model explains where time goes in a 100,000-file cold build and why the render layer stays within budget. Estimates assume 10 KB average file size, 8-core machine, NVMe storage.

```
Total budget: 30 seconds

[Tier 1 — Scanner]                          8–12 s   I/O bound
  File walk + .gitignore filter
  Blake3 hash per file
  PDF index-only extraction (if applicable)
  Image EXIF extraction

[Tier 2 — Query Engine]                     1–2 s    CPU bound
  Arrow RecordBatch assembly
  DataFusion SQL: wikilink resolution,
    backlink indexing, Tarjan SCC
  Build EdgeLookup, HookSet, TemplateEnv

[Tier 3 — Renderer, Rayon phase]           ~5–9 s   CPU bound (parallel)
  Per-file (all inside one Rayon task):
    Wikilink pre-process    ~0.5–1 s total
    pulldown-cmark parse    ~3–4 s total      (3.8 s at 100k per benchmark)
    syntect highlight       ~1–2 s total      (varies by code density)
    MiniJinja render        ~0.5 s total      (4.5 µs × 100k pages)
    Render hook dispatch    < 0.1 s total     (cached HookSet, no I/O)

[Tier 3 — Writer, Tokio phase]             ~3–5 s   I/O bound (async)
  tokio::fs::write per page (streamed)

Total estimate: 17–28 s ✓ within 30 s target
```

**Key insight:** The render layer (Tier 3 Rayon phase) is CPU-bound and parallelizes almost perfectly across cores. On an 8-core machine it consumes roughly 5–9 seconds of wall time but ~40–72 seconds of CPU time. Spending 450 ms of that on MiniJinja template rendering versus 92 ms on Rinja is invisible against the parse and highlight costs.

The bottleneck that determines whether Tembo hits 30 seconds is **disk read speed in Tier 1** and **disk write speed in Tier 3** — not the template engine.

---
