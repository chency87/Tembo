# Architecture And Roadmap

Tembo's architecture centers on a clear separation between source files, indexing, querying, and rendering. Understanding this structure helps you predict behavior and extend the system effectively.

## High-Level Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                        Vault Source                              │
│   (Markdown notes, images, PDFs, sessions/)                      │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                     Scanner Module                               │
│   - Walk filesystem with .gitignore support                      │
│   - Classify files by MIME type                                 │
│   - Parse Markdown frontmatter and content                       │
│   - Extract wikilink references                                 │
│   - Track incremental state in SQLite                           │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                     Resolver Module                              │
│   - Build lookup indices (path, title, alias)                    │
│   - Resolve wikilinks to target files                           │
│   - Detect broken and ambiguous links                           │
│   - Detect cyclic reference chains                              │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                     Arrow Projection                              │
│   - Convert domain rows to Arrow record batches                  │
│   - Register knowledge tables from sessions/                     │
│   - Create derived views (backlinks, enriched docs)              │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                   Query Engine (DataFusion)                      │
│   - SQL query execution                                          │
│   - External dataset joins (CSV, JSON, Parquet)                  │
│   - Integrity checks via SQL                                    │
│   - Knowledge review proposal detection                         │
└─────────────────────────────────────────────────────────────────┘
                              │
              ┌───────────────┴───────────────┐
              ▼                               ▼
┌─────────────────────────┐     ┌─────────────────────────┐
│     Renderer Module     │     │    Update Module        │
│   - Generate static HTML │     │   - Write session data  │
│   - Apply themes        │     │   - Journal operations  │
│   - Incremental output  │     │   - Proposal detection  │
└─────────────────────────┘     └─────────────────────────┘
              │                               │
              ▼                               ▼
┌─────────────────────────┐     ┌─────────────────────────┐
│     Static Site UI      │     │    Parquet Mirror      │
│   (.tembo/site/)        │     │   (.tembo/mirror/)     │
└─────────────────────────┘     └─────────────────────────┘
```

## Core Pipelines

### Build-Time Pipeline

The index/render pipeline transforms source files into queryable data:

1. **Scan**: Walk the vault filesystem, respecting `.gitignore`
2. **Classify**: Determine file type (Markdown, image, PDF, unsupported)
3. **Parse**: Extract frontmatter, content, and references from supported files
4. **Resolve**: Match wikilinks to target files, detect issues
5. **Project**: Convert to Arrow format and register with DataFusion
6. **Query**: Execute SQL and integrity checks
7. **Render**: Optionally generate HTML with themes

### Write-Time Pipeline

The update pipeline handles knowledge writes:

1. **Accept**: Receive structured update request (e.g., session append)
2. **Journal**: Record pending operation in SQLite
3. **Write**: Create or update Markdown files in vault
4. **Detect**: Find proposal candidates via DataFusion joins
5. **Persist**: Store proposal state in SQLite
6. **Invalidate**: Mark Parquet mirror as stale for next query
7. **Ready**: Let subsequent queries rebuild from updated vault

## Module Boundaries

### tembo-core

The core library owns:
- Logical table definitions (nodes, edges, assets, documents)
- Indexing and parsing logic
- Wikilink resolution
- Query engine and DataFusion integration
- Rendering pipeline
- Update operations

Public API in `lib.rs`:
```rust
pub fn build_index(root: &Path, config: &TemboConfig) -> Result<VaultIndex>
pub async fn build_query_engine(root: &Path, config: &TemboConfig) -> Result<QueryEngine>
pub async fn build_query_engine_with_datasets(...) -> Result<QueryEngine>
```

### tembo-cli

The CLI wrapper provides:
- Command-line argument parsing
- Vault bootstrap (`new`)
- File-based config loading
- Preview server (`serve`)
- User-friendly output formatting

### tembo-agent

The agent crate owns:
- WAL-triggered orchestration jobs
- bounded context assembly over DataFusion query results
- provider adapters for draft synthesis
- deterministic first-pass compaction/refinement jobs
- submission of draft proposals back through `tembo-core`

### State Management

| State Type | Storage | Purpose |
|------------|---------|---------|
| Operational | `.tembo/state/state.db` (SQLite) | Incremental scans, update journal |
| Query | `.tembo/mirror/` (Parquet) | Knowledge table mirror |
| Config | `~/.tembo/config.toml`, `<vault>/.tembo/config.toml` | User preferences |
| Output | `.tembo/site/` | Rendered HTML site |

### Data Flow Principles

1. **Source of Truth**: Vault Markdown files are never modified by Tembo
2. **Derived State**: All indexes, queries, and renders derive from source files
3. **Incremental Updates**: State is cached and invalidated on source changes
4. **SQL everywhere**: Integrity checks and knowledge detection use SQL
5. **No separate content model**: Rendering consumes the same indexed data

## Current Implementation Status

### Implemented

- [x] Vault bootstrapping with `tembo new`
- [x] Incremental vault scanning for Markdown, images, PDFs
- [x] Persisted build state in SQLite
- [x] Path-first wikilink resolution with title/alias fallback
- [x] Cycle detection in reference graph
- [x] Core tables: `nodes`, `edges`, `assets`
- [x] Knowledge projection: `documents`, `all_docs`, `all_docs_enriched`
- [x] Session tables from `sessions/` directories
- [x] SQL-backed integrity checks
- [x] Themed HTML rendering with navigation and backlinks
- [x] Vault-local and built-in themes
- [x] Custom CSS layering
- [x] Incremental rendering (skip unchanged pages)
- [x] Unified update journaling
- [x] Proposal generation for session writes
- [x] Overlap-based review detection
- [x] Agent orchestration crate (`tembo-agent`)
- [x] First refinement job (`session_to_wiki_compaction`)

### Deferred

- [ ] Image metadata extraction (dimensions, EXIF)
- [ ] PDF metadata extraction (title, page count)
- [ ] Browser-facing published-site search
- [ ] Richer semantic promotion workflows
- [ ] Full contradiction detection
- [ ] Proposal commit workflows
- [ ] Larger-vault concurrency optimizations

## Design Decisions

### Why Markdown as Source?

- Human-readable and version-controllable
- Ubiquitous tooling support
- Frontmatter provides structured metadata
- Easy for both humans and agents to author

### Why DataFusion?

- Excellent SQL support with Arrow integration
- Native joins with external datasets
- Performance for analytical queries
- Extensible for custom functions

### Why Incremental State?

- Large vaults can have thousands of files
- Most files change rarely
- Caching parsed results avoids repeated I/O
- SQLite provides ACID guarantees for operational state

### Why Parquet Mirror?

- Fast query startup (avoid rebuild on every query)
- Compatible with external tools
- Columnar format efficient for analytical workloads

## Extending the System

### Adding a New File Type

1. Update `mime.rs` to classify the new type
2. Add parsing logic in `scanner/parse.rs`
3. Update `NodeRow` if needed
4. Add tests in `scanner/mod.rs`

### Adding a New Diagnostic

1. Add diagnostic kind to `diagnostics.rs`
2. Emit diagnostic in appropriate module
3. Add SQL integrity check if applicable
4. Document in `rendering-and-diagnostics.md`

### Adding a New Table

1. Define schema in appropriate module
2. Add projection logic
3. Register with DataFusion in `query/engine.rs`
4. Add introspection tables if needed

## Roadmap Considerations

When planning new features, preserve:

1. **Table stability**: Keep `nodes`, `edges`, `assets`, `documents` contracts stable
2. **Incremental compatibility**: New features should support incremental processing
3. **SQL-first**: Use SQL for integrity and knowledge detection
4. **Source-only writes**: Never modify vault source files

For the concise non-mdBook architecture note, see `docs/plans/tembo_srd.md`.
