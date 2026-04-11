# Tembo
## Current Architecture And Roadmap

**Status:** active Rust/DataFusion prototype
**Updated:** 2026-04-11

## What Tembo Is

Tembo is a Rust tool for turning a local vault into a queryable knowledge server. It indexes Markdown notes and related assets into relational tables, renders a browsable web UI, and runs SQL over the resulting graph and knowledge tables through DataFusion.

Implemented today: vault bootstrap, indexing, diagnostics, SQL querying, preview serving, Markdown note rendering, built-in and vault-local themes, optional custom CSS, incremental parse/render reuse, and vault-native knowledge tables compiled from `sessions/`.

Deferred work remains: richer asset metadata extraction, published-site search, and broader semantic workflows over the knowledge layer.

## Current Implemented Scope

### Inputs

- Markdown notes
- image files
- PDF files
- session history stored as Markdown under `sessions/<session_id>/`

Unsupported files are skipped and emitted as diagnostics. Vault scanning respects `.gitignore`.

### Query Surface

Tembo currently registers these core vault tables:

- `nodes`
- `edges`
- `assets`
- `pages`

It also registers these knowledge tables when session files are present:

- `dialogues`
- `sessions`
- `messages`
- `message_components`
- `entities`
- `aliases`
- `events`
- `participants`
- `time_spans`
- `source_support`
- `benchmark_questions`
- `benchmark_evidence`

Derived SQL views include:

- `backlinks`
- `session_context`
- `component_evidence`
- `event_context`

DataFusion is the primary query layer for these tables, views, integrity checks, and external structured datasets.

### Rendering And Preview

- Markdown notes render to `.html` pages under vault-relative paths
- resolved note links become internal page links
- resolved image embeds render as `<img>` tags
- referenced assets are copied into the output tree
- rendered note pages include navigation, breadcrumbs, table of contents, and backlinks
- built-in themes are selected by `theme.name`
- vault-local themes use one structured contract only:

```text
.tembo/themes/<name>/
  theme.toml
  layouts/page.html
  static/css/main.css
```

- optional custom CSS is linked after the active theme stylesheet
- `tembo serve` renders first, then serves the emitted output tree with `/` mapping to `index.html` when present and extensionless `.html` fallback for note routes

### Config

Tembo loads config in this order:

1. `~/.tembo/config.toml`
2. `<vault>/.tembo/config.toml`

Vault config overrides global config field-by-field, and CLI flags override both.

Current file-backed settings include:

- `strict`
- `site.title`
- `site.base_url`
- `site.language`
- `theme.name`
- `params.*`
- `markup.*`
- `markup.highlight.*`
- `render.theme_dir`
- `render.css`

Relative `render.theme_dir` and `render.css` paths resolve from the directory that owns the config file.

### Diagnostics

Current diagnostic kinds:

- `broken_link`
- `ambiguous_link`
- `cycle_detected`
- `invalid_frontmatter`
- `orphaned_asset`
- `broken_entity`
- `unsupported_file`

Integrity checks already run through DataFusion. Current SQL-backed checks include orphaned assets and `Model` nodes missing `version` metadata.

### External Datasets

The query engine can register external datasets in the same DataFusion session for joins against vault tables.

Supported formats today:

- `csv`
- `json`
- `parquet`

## Current Technical Shape

### Crates

- `crates/tembo-core`
  indexing, rendering, diagnostics, knowledge projection, and query engine
- `crates/tembo-cli`
  CLI wrapper, vault bootstrap, and preview server

### State Boundary

Mutable operational state lives under `.tembo/state/state.db`. That state is used for incremental parse reuse, incremental render reuse, and cleanup of stale rendered outputs, while DataFusion remains the analytical query layer over the current vault and knowledge projections.

## Deferred Work

These are not live behavior yet:

- populated image metadata extraction
- populated PDF metadata extraction
- browser-facing published-site search
- broader semantic promotion and update workflows over the knowledge layer
- larger-vault performance work beyond the current incremental pipeline

## Direction

Near-term work should preserve Tembo's stable DataFusion-facing contracts:

- core vault tables
- derived SQL views
- normalized knowledge tables
- preview and rendering behavior that consumes the same indexed data model

That keeps indexing, querying, diagnostics, and rendering aligned without introducing parallel content models.

## Canonical References

- [README.md](/workspaces/tembo/README.md)
- [docs/src/](./../src)
