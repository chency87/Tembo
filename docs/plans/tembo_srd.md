# Tembo
## System Requirements Document
**Version:** 1.0.0-Draft  · **Status:** Architecture & Planning

---
> **If the vault is file-based and requires full scans, why not use a database?**
## Table of Contents

1. [What is Tembo?](#1-what-is-tembo)
2. [Requirements](#2-requirements)
3. [Architecture](#3-architecture)
4. [Data Schema](#4-data-schema)
5. [Build Cache & Incremental Strategy](#5-build-cache--incremental-strategy)
6. [Open Design Decisions](#6-open-design-decisions)
7. [Development Roadmap](#7-development-roadmap)
8. [Competitive Landscape](#8-competitive-landscape)
9. [Known Edge Cases](#9-known-edge-cases)

---

## 1. What is Tembo?

Tembo is a high-performance, Rust-native build tool that turns a large filesystem of Markdown notes, PDFs, and images into a published static website. Unlike conventional static site generators, Tembo treats the entire vault as a **queryable relational database** — every file becomes a row, every wikilink becomes an edge — enabling cross-vault SQL queries, automated backlink indexing, and build-time graph integrity checks that no existing tool supports at 100,000-file scale.

Tembo is **not an editor** and **not a runtime server**. Authors write content in any Markdown-compatible tool (Obsidian, VS Code, etc.). Tembo runs as a CLI at build time and emits a pure static HTML site that can be deployed anywhere without a backend.

> **Why "Tembo"?** Tembo is Swahili for elephant — an animal that remembers everything and is powerful at scale. The elephant never forgets; neither does the graph.

### 1.1 The Problem Tembo Solves

Existing tools each solve half the problem:

- **Obsidian** excels at interactive graph-linked note-taking but cannot publish a static site from a 100,000-file vault, and its query system (Dataview) is a JavaScript plugin, not a first-class SQL engine.
- **Hugo** is the world's fastest static site generator but has no concept of wikilinks, backlinks, or graph-aware queries. Building relational navigation in Hugo requires hand-crafting data files.
- **No existing tool** combines relational graph queries, high-scale static output, and build-time integrity checking in a single pipeline.

Tembo fills this gap: a build-time relational graph engine that enforces link integrity, supports full ANSI SQL over the vault schema, and emits a server-free static site in under 30 seconds for 100,000 files.

### 1.2 Who Uses Tembo?

| User | Need |
| :--- | :--- |
| Knowledge authors | Writers and researchers who maintain large Markdown vaults in Obsidian or VS Code and want to publish them as navigable static sites. |
| Engineering teams | Teams running agent-based workflows (e.g., ZeroClaw / Codara) that need machine-readable build diagnostics and programmatic site generation from structured notes. |
| Documentation maintainers | Owners of large technical wikis who need cross-document integrity checks, broken-link detection, and relational navigation ("all pages tagged X that link to Y"). |

---

## 2. Requirements

### 2.1 Functional Requirements

#### Ingestion

- Accept Markdown (`.md`), PDF (`.pdf`), and image (`.png`, `.jpg`, `.svg`) files as first-class inputs.
- Automatically extract EXIF data and pixel dimensions from images.
- Extract PDF metadata (title, author, page count, first 512 characters) in **index-only mode** by default; opt-in full-text extraction per file or glob pattern via `tembo.toml`.
- Respect `.gitignore` patterns during directory crawl.
- Emit a `ScanRecord` per file through a bounded channel — content strings must never accumulate in-memory for all files simultaneously.

#### Graph & Linking

- Parse `[[Wikilink]]` syntax and resolve targets against the `nodes` table.
- Support `aliases` frontmatter field so `[[Short Name]]` resolves to a file whose title differs.
- Build a global backlink index as a materialized SQL view over the `edges` table.
- Detect **broken links** (unresolved target) and **ambiguous links** (multiple candidates) at build time.
- Detect circular dependencies across entity-to-entity relations using Tarjan's strongly connected component (SCC) algorithm.

#### Data Model

- Expose three logical tables — `nodes`, `edges`, `assets` — as Apache Arrow `RecordBatch`es queryable via ANSI SQL (DataFusion).
- Provide typed columns for common frontmatter fields (`tags`, `aliases`, `date`); non-standard fields spill into a `Map<Utf8,Utf8>` metadata column.
- Support specialized node types — `Note`, `Entity`, `Model`, `Asset` — with type-specific validation rules. Define these as **SQL Constraints** (Check Constraints). For example, a `Model` node must have a `version` key in its `metadata` map. You can implement this as a DataFusion query that runs at the end of Tier 2 and emits errors if the result set is non-empty.
- Track a Blake3 content hash per file for incremental invalidation.

#### Build Pipeline

- **Cold build:** scan, index, resolve, and render 100,000 files to disk.
- **Hot build:** detect changed files via hash comparison and re-render only affected pages and their transitive dependents.
- Cache intermediate state to `.tembo-cache/` as Parquet files; restore on subsequent builds.
- Emit structured `BuildDiagnostic` JSON on `stderr` for every broken link, ambiguous link, or integrity violation; support `--strict` flag to make errors fatal.
- Provide a `tembo new --type <entity|model|note>` CLI scaffold command to pre-populate correct YAML frontmatter.

### 2.2 Non-Functional Requirements

| Metric | Target | Constraint Notes |
| :--- | :--- | :--- |
| Cold build throughput | < 30 s for 100,000 files | Requires Rayon parallelism on ingestion and Tokio async I/O on the write tier. |
| Hot build latency | < 500 ms (incremental) | Only changed nodes and their transitive dependents are re-rendered. |
| Memory ceiling (RSS) | < 4 GB at 100,000 files | `content_raw` must NOT reside in in-memory Arrow buffers; streamed from disk on demand. |
| Memory safety | No unsafe blocks in core crates | Rust ownership model; all link integrity verified at build time, not at runtime. |
| Portability | Linux, macOS, Windows | No OS-specific I/O primitives; Docker image provided as primary deployment target. |
| Agent compatibility | JSON-line output on `stderr` | Machine-readable `BuildDiagnostic` schema for ZeroClaw / Codara integration. |

---

## 3. Architecture

Tembo is organized into three tiers. Each tier has a single responsibility, a defined crate dependency set, and a defined concurrency model. No tier holds global mutable state visible to another tier.

```
┌──────────────────────────────────────────────────────────────┐
│  Tier 1 · Scanner           ignore + rayon + image + lopdf   │
│  Storage & Ingestion                                         │
│  Parallel file walk → ScanRecord channel → hash + extract   │
└──────────────────────┬───────────────────────────────────────┘
                       │ bounded channel
┌──────────────────────▼───────────────────────────────────────┐
│  Tier 2 · Query Engine      datafusion + arrow + parquet     │
│  Logical Layer                                               │
│  TableProvider → nodes / edges / assets → SQL views         │
└──────────────────────┬───────────────────────────────────────┘
                       │ read-only Arrow slices
┌──────────────────────▼───────────────────────────────────────┐
│  Tier 3 · Renderer          rinja + tokio                    │
│  Presentation                                                │
│  SQL views → templates → parallel async HTML writes         │
└──────────────────────────────────────────────────────────────┘
```

### Tier 1 — Scanner (Storage & Ingestion)

**Crates:** `ignore`, `rayon`, `image`, `lopdf` / `pdfium`

Multi-threaded recursive directory walk respecting `.gitignore`. Each file is hashed (Blake3) and dispatched as a `ScanRecord` into a bounded channel consumed by the indexer. Image EXIF and dimensions are extracted inline. PDF extraction runs in two modes:

- **Index-only (default):** title, author, page count, first 512 characters.
- **Full-text (opt-in):** enabled per file or glob in `tembo.toml`. Carries a significant latency and memory cost at scale — must be benchmarked before enabling globally.

> ⚠️ **Memory constraint:** Raw content strings must not accumulate across all files. The channel is bounded; the scanner blocks if the indexer falls behind. `content_raw` is written to a disk-backed Arrow IPC sidecar and materialized on demand during rendering only — never held in the main `RecordBatch`.

### Tier 2 — Query Engine (Logical Layer)

**Crates:** `datafusion`, `arrow`, `parquet`

A custom `TableProvider` maps filesystem metadata into Arrow `RecordBatch`es, exposing three logical tables: `nodes`, `edges`, `assets`. All site collections, navigation trees, backlink indexes, and integrity checks are expressed as ANSI SQL views over these tables.

> **Concurrency model:** Rayon handles CPU-bound batch work (hashing, parsing). Tokio handles async I/O on output writes. These runtimes must not be nested — use a single Tokio runtime with `spawn_blocking` as the bridge to Rayon work.

### Tier 3 — Renderer (Presentation)

**Crates:** `rinja`, `tokio`

SQL views populate Rinja type-safe templates with backlinks, entity data, and navigation. Each page render is an independent Tokio task consuming read-only Arrow slices — no shared mutable state between pages. HTML is streamed to disk as each task completes rather than buffered in memory first.

> **Error contract:** Broken links and integrity violations are collected and emitted as `BuildDiagnostic` JSON on `stderr`. Warnings do not abort the build; errors do when `--strict` is passed.

---

## 4. Data Schema

Tembo exposes three logical Arrow tables. All are queryable via DataFusion SQL. The `nodes` table is the primary record; `edges` and `assets` are related via foreign key on `path`.

> **Schema design note:** `tags`, `aliases`, and `date` are promoted to typed columns rather than kept in the spillover `metadata` map. Arbitrary `Map<Utf8,Utf8>` fields require custom UDFs for SQL filtering. Typed columns enable standard predicates — `WHERE ARRAY_CONTAINS(tags, 'research')` or `WHERE date > '2024-01-01'` — with no extension code.

### 4.1 `nodes` — One Row Per File

| Column | Type | Description |
| :--- | :--- | :--- |
| `path` | `Utf8` (PK) | Relative path from vault root. Primary key across all three tables. |
| `title` | `Utf8` | Extracted from YAML `title:`; falls back to filename stem. |
| `mime_type` | `Utf8` | e.g. `text/markdown`, `application/pdf`, `image/png` |
| `entity_type` | `Utf8` (enum) | One of: `Note \| Entity \| Model \| Asset` |
| `content_hash` | `Utf8` | Blake3 hex digest of raw file bytes. Used for incremental invalidation. |
| `tags` | `List<Utf8>` | Typed column for `tags:` frontmatter. Enables indexed SQL filtering without UDFs. |
| `aliases` | `List<Utf8>` | Alternate titles used for Wikilink resolution. |
| `date` | `Date32` | Typed column for `date:` frontmatter (ISO 8601). |
| `metadata` | `Map<Utf8,Utf8>` | Spillover key-value store for non-standard frontmatter fields. |
| `references` | `List<Utf8>` | Outbound Wikilink targets as raw strings, pre-resolution. |
| `content_raw` | `Utf8` (lazy) | **Not held in-memory.** Materialized on demand from disk/sidecar IPC during render only. |

### 4.2 `edges` — One Row Per Link

| Column | Type | Description |
| :--- | :--- | :--- |
| `source_path` | `Utf8` (FK) | Path of the file containing the link. Foreign key → `nodes.path` |
| `target_path` | `Utf8` (FK, nullable) | Resolved target file path. `NULL` when the link is broken. |
| `raw_target` | `Utf8` | Original Wikilink text before resolution, e.g. `[[Note]]` → `Note` |
| `link_type` | `Utf8` (enum) | One of: `wikilink \| embed \| frontmatter_ref` |
| `is_broken` | `Boolean` | `true` when `target_path` is `NULL` after full resolution pass. |
| `ambiguous` | `Boolean` | `true` when multiple files matched `raw_target`; resolved per ambiguity policy. |

### 4.3 `assets` — One Row Per Binary Asset

| Column | Type | Description |
| :--- | :--- | :--- |
| `path` | `Utf8` (FK) | Foreign key → `nodes.path` |
| `mime_type` | `Utf8` | Detected from magic bytes, not file extension. |
| `file_size_bytes` | `Int64` | Raw file size in bytes. |
| `img_width` | `Int32` (nullable) | Image width in pixels. `NULL` for non-image files. |
| `img_height` | `Int32` (nullable) | Image height in pixels. `NULL` for non-image files. |
| `pdf_page_count` | `Int32` (nullable) | Total page count. `NULL` for non-PDF files. |
| `pdf_title` | `Utf8` (nullable) | Title extracted from PDF document metadata, if present. |
| `exif_created` | `Timestamp` (nullable) | `DateTimeOriginal` from image EXIF. `NULL` if not present. |

---

## 5. Build Cache & Incremental Strategy

The incremental pipeline uses a content-addressable cache backed by Parquet files written to `.tembo-cache/` at vault root. On each build, Tembo reads the cache, compares content hashes, and restricts work to the changed set and its transitive dependents.

| Cache Artifact | Invalidation Trigger | Scope |
| :--- | :--- | :--- |
| `nodes.parquet` | File `content_hash` changed, or file added/deleted. | Per-file row. |
| `edges.parquet` | Any `nodes` row invalidated. | Full table rebuild. |
| `assets.parquet` | Asset `content_hash` changed. | Per-asset row. |
| Rendered HTML | Node row changed, or any inbound/outbound edge invalidated. | Per-page, transitive via edge graph. |

**Why is `edges` a full rebuild?** A single file rename can invalidate O(N) edges, making per-row invalidation unsafe without a complete diff. For very large vaults this may strain the 500 ms hot-build target.

> **Mitigation:** A two-phase strategy can reduce this cost — diff `nodes` first, then re-resolve only edges whose `source_path` or `target_path` is in the changed set. The remaining edges are loaded from cache unchanged. This is recommended if hot-build benchmarks exceed target.

---

## 6. Open Design Decisions

The following decisions must be made and recorded before or during the relevant phase. Each blocks a downstream implementation choice.

| Decision | Description | Status |
| :--- | :--- | :--- |
| **Link ambiguity policy** | When `[[Note]]` matches files in multiple directories, the engine must have a defined resolution rule. Candidates: (a) shortest path wins, (b) nearest ancestor wins, (c) build error — require `[[folder/Note]]` disambiguation. | 🔴 Required before Phase 2 |
| **PDF extraction scope** | Full-text extraction of all PDFs at 100k scale has significant cost. Proposed default: index-only. Opt-in full-text via `tembo.toml` per file or glob. Benchmark `pdfium` vs. `lopdf` vs. `pdf-extract` before committing. | 🔴 Required before Phase 1 complete |
| **Circular dependency policy** | Cycles detected by Tarjan's SCC. Decide: (a) cycles always fatal, (b) cycles in `Note` are warnings but fatal in `Entity`/`Model`, (c) configurable per `entity_type`. | 🔴 Required before Phase 2 |
| **Error reporting contract** | Proposed: `BuildDiagnostic` JSON on `stderr` including `source_path`, `error_kind`, `raw_target`, and line number. `--strict` flag makes all errors fatal. | 🟡 Proposed — confirm before Phase 3 |
| **Concurrency model** | Rayon and Tokio must not be nested. Pattern: single Tokio runtime + Rayon pool via `spawn_blocking`. Codify permitted crates per tier in `CONTRIBUTING.md`. | 🟡 Proposed — confirm before Phase 1 |
| **Asset pipeline (v1.x)** | Tembo v1.0 outputs HTML only. Recommended path: Tembo HTML → Hugo or Vite asset pipeline in a separate CI step. Document the handoff contract. | 🔵 Roadmap item for v1.x |
| **Full-text search** | Options: (a) emit a JSON index consumable by Pagefind or Lunr.js, (b) leave to the asset pipeline layer. | 🔵 Decide before Phase 3 |

---

## 7. Development Roadmap

Three sequential phases. Phases 2 and 3 each have a hard prerequisite decision that must be resolved before work begins.

### Phase 1 — High-Speed Indexer

_Entry condition: none._

- [ ] Implement parallel file crawler with Rayon; emit `ScanRecord` structs via bounded channel.
- [ ] Build Arrow schemas for `nodes`, `edges`, and `assets` tables.
- [ ] Implement custom `TableProvider` for DataFusion; validate round-trip SQL queries.
- [ ] Implement Blake3 content hashing and initial cache write to Parquet.
- [ ] **Benchmark PDF extraction crates** (`pdfium` vs. `lopdf`) and resolve the PDF extraction scope decision before this phase is complete.
- [ ] Performance gate: ingest 100,000 files and write `nodes.parquet` in < 15 seconds.

### Phase 2 — Relational Resolver

_Entry condition: **link ambiguity policy** decision must be recorded._

- [ ] Implement Wikilink parsing and `UNNEST` expansion into the `edges` table.
- [ ] Build global backlink index as a materialized SQL view.
- [ ] Implement Tarjan's SCC cycle detection on the entity graph.
- [ ] Image EXIF/dimension extraction; PDF index-only metadata extraction.
- [ ] Broken link and ambiguous link detection; populate `edges.is_broken` and `edges.ambiguous`.
- [ ] Incremental cache read/invalidation: per-node for `nodes.parquet`; full-rebuild for `edges.parquet`.

### Phase 3 — Build & Deploy

_Entry condition: **error reporting contract** must be confirmed._

- [ ] Integrate Rinja templates; implement parallel async HTML writes via Tokio tasks. Stream to disk per-page — do not buffer all output in memory.
- [ ] Implement `BuildDiagnostic` JSON reporting to `stderr`; add `--strict` flag.
- [ ] CLI JSON-line output mode for ZeroClaw / Codara agent integration.
- [ ] Implement `tembo new --type <entity|model|note>` scaffold command.
- [ ] Performance regression suite: cold build ≤ 30 s, hot build ≤ 500 ms, RSS ≤ 4 GB at 100,000 files.
- [ ] Docker image with reproducible build; CI pipeline with automated regression tests.

---

## 8. Competitive Landscape

Tembo occupies a gap between two adjacent platforms. Understanding their architectures clarifies why Tembo's design choices are deliberate rather than accidental.

### 8.1 Obsidian

Obsidian is an Electron-based interactive note-taking application. Its internal `MetadataCache` pre-parses all vault files on load and maintains a live, event-driven index of links, headings, tags, and frontmatter. The graph view renders this cache as a force-directed node graph.

| Characteristic | Detail |
| :--- | :--- |
| Storage | Flat Markdown files + in-memory `MetadataCache` (TypeScript objects). No SQL engine. |
| Graph queries | Dataview plugin (JS-based DQL); Obsidian Bases (v1.9+, SQL-like but limited to single-table queries). No joins, no `UNNEST` over link arrays. |
| Incremental update | Event-driven: a file-system change triggers re-parse of only the modified file, then fires a `changed` event to downstream consumers. |
| Scale limit | Stress-tested at 10,000 files (v0.5.0). Community reports degradation above ~50,000 files due to V8 heap limits and synchronous `MetadataCache` updates. |
| Output | Interactive Electron app. Optional Obsidian Publish (hosted, paid). No self-hosted static output. |

**Lessons adopted into Tembo:**

- **Event-driven incremental cache:** Tembo's hot-build mirrors Obsidian's per-file re-index trigger — only the changed file and its transitive edge dependents are reprocessed.
- **Resolved vs. unresolved link separation:** The `edges.is_broken` boolean directly reflects Obsidian's `resolvedLinks` / `unresolvedLinks` distinction in its `MetadataCache` API.
- **Aliases for Wikilink resolution:** The `aliases: List<Utf8>` column in `nodes` is adopted from Obsidian's frontmatter spec so `[[Short Name]]` resolves to a file with a different full title.

### 8.2 Hugo

Hugo is the world's fastest open-source static site generator, written in Go. It compiles Markdown content through Go HTML templates and emits a complete static site, typically at under 1 ms per page. It has no concept of wikilinks, backlinks, or graph queries — navigation is expressed via taxonomies and content section trees defined in configuration.

| Characteristic | Detail |
| :--- | :--- |
| Storage | Markdown files + YAML/TOML/JSON data files. No runtime database. |
| Build model | Template compilation: each page is rendered in an independent goroutine with no shared mutable state — the primary architectural reason for Hugo's speed. |
| Graph / linking | No native wikilink resolution. Backlinks require manual shortcode workarounds. |
| Scale | Proven at millions of pages. The 2024 "million-page release" introduced streaming builds: HTML is written to disk as rendered rather than buffered in memory. |
| Asset pipeline | Built-in PostCSS, Sass, JavaScript bundling, minification, and image processing — a complete frontend toolchain with no external dependencies. |
| Output | Pure static HTML/CSS/JS. No server required. Deploys to any CDN or object storage. |

**Lessons adopted into Tembo:**

- **Streaming write tier:** Tembo's Tier 3 renderer writes HTML per-page to disk immediately upon task completion, mirroring Hugo's million-page streaming strategy. All-output-in-memory buffering is explicitly prohibited.
- **Independent-task parallelism:** Each page render is a Tokio task with read-only Arrow slice inputs — the same stateless architecture that makes Hugo goroutines fast.
- **Archetype scaffold command:** `tembo new --type entity` mirrors Hugo's archetype system, pre-populating correct YAML frontmatter for each node type.
- **Asset pipeline gap:** Tembo v1.0 outputs HTML only. The recommended composability path is Tembo HTML output fed into a Hugo or Vite asset pipeline as a separate CI step.

### 8.3 Feature Comparison Matrix

| Capability | Obsidian | Hugo | **Tembo** |
| :--- | :---: | :---: | :---: |
| Wikilink resolution | ✅ | ❌ | ✅ |
| Native backlink index | ✅ | ❌ | ✅ |
| SQL / graph-aware queries | 🟡 | ❌ | ✅ |
| Typed Entity / Model schema | 🟡 | 🟡 | ✅ |
| PDF & image metadata extraction | 🟡 | 🟡 | ✅ |
| Build-time broken link errors | ❌ | ❌ | ✅ |
| Incremental rebuild | ✅ | ✅ | ✅ |
| 100,000+ file scale | ❌ | ✅ | ✅ |
| Pure static output (no runtime) | ❌ | ✅ | ✅ |
| Memory-safe runtime | ❌ | 🟡 | ✅ |
| Agent / machine-readable CLI | ❌ | 🟡 | ✅ |
| Built-in CSS / JS asset pipeline | ❌ | ✅ | ❌ |
| Interactive editing UI | ✅ | ❌ | ❌ |
| Plugin / theme ecosystem | ✅ | ✅ | ❌ |

_✅ Native support · 🟡 Partial or via plugin · ❌ Not supported_

### 8.4 Tembo: Advantages and Limitations

**Advantages**

- SQL is a far more powerful and composable query language than Dataview's JS API or Hugo's Go templates. Collections, navigation, and integrity checks are all uniform SQL views — no separate DSL.
- Arrow columnar storage enables vectorized cross-vault aggregations (tag counts, entity degree distributions) impossible in either competitor.
- Rust's ownership model eliminates GC pauses and memory bugs that affect Hugo (Go GC) and Obsidian (V8 heap) at high file counts. Predictable latency matters at 100,000-file scale.
- First-class typed schema for `Entity` and `Model` nodes enables referential integrity enforcement at build time — something neither competitor models.
- Agent-native design: structured `BuildDiagnostic` JSON-line output on `stderr` is purpose-built for ZeroClaw / Codara integration.
- Pure static output: no Electron runtime, no backend server required for the published site.

**Limitations (v1.0)**

- No interactive editing UI. Authors must use a separate editor (Obsidian, VS Code) — Tembo is a build tool only.
- No CSS/JS asset pipeline. Hugo ships PostCSS, Sass, and bundling natively; Tembo outputs HTML only in v1.0.
- No plugin or theme ecosystem at launch. Both Obsidian (1,000+ plugins) and Hugo (500+ themes) have large communities.
- DataFusion is younger than Hugo's template engine or Obsidian's `MetadataCache`. SQL edge cases (complex `UNNEST`, nested structs) may surface during Phase 2.
- No native client-side search in output. Hugo integrates Pagefind/Lunr.js; Tembo has no plan for a search index in v1.0.
- Higher implementation complexity: the three-tier Rust + Arrow + Rinja stack requires more specialized knowledge than Hugo's single Go binary.

> **Positioning:** Tembo is not a replacement for Obsidian (no live editor) or Hugo (no asset pipeline). It occupies the unserved intersection: a build-time relational graph engine that turns a large Markdown vault into a queryable schema and emits a static site. The intended workflow is: **authors write in Obsidian or VS Code → Tembo builds and validates the graph → Hugo or Vite handles CSS/JS → deploy to any CDN.**

---

## 9. Known Edge Cases

These scenarios must be handled correctly for Tembo to be reliable at scale. Each maps to the development phase in which it must be addressed.

| Edge Case | Description | Mitigation | Phase |
| :--- | :--- | :--- | :---: |
| **Link ambiguity** | `[[Note]]` matches files at `notes/Note.md` and `archive/Note.md`. | Resolution policy must be decided before Phase 2 (§6). `edges.ambiguous` is always populated regardless of policy. | 2 |
| **Broken asset reference** | A file contains `![[diagram.png]]` but `diagram.png` does not exist. | Detected in the Phase 2 broken-link pass. Emitted as `BuildDiagnostic` with `error_kind: broken_embed`. | 2 |
| **Circular entity relations** | `Entity A` has a `frontmatter_ref` to `Entity B`, which refs back to `A`. | Detected by Tarjan's SCC in Phase 2. Whether this is an error or warning is an open decision (§6). | 2 |
| **File rename** | A file is renamed — all inbound wikilinks become broken in one hot build. | Full edge-table rebuild catches this. `BuildDiagnostic` output lists all newly broken links with `source_path` and `raw_target`. | 2 |
| **Large PDF in full-text mode** | A 500-page PDF consumes significant memory and time in full-text extraction. | Index-only is the default. Full-text mode should emit a CLI warning when `pdf_page_count > N` (threshold TBD). | 1 |
| **`content_raw` memory ceiling** | Holding raw content for 100,000 files in Arrow `Utf8` buffers simultaneously would likely exceed the 4 GB RSS target. | Sidecar IPC pattern (§3 Tier 1): `content_raw` is never in the main `RecordBatch`. Materialized on demand during render only. | 1 |
| **Concurrency runtime mixing** | Nesting Tokio async calls inside Rayon thread-pool workers causes panics or deadlocks. | Strict tier separation with `spawn_blocking` as the sole bridge. Enforced via CI lint rule. | 1 |

---

_Tembo · System Requirements Document · v1.0.0-Draft · Zhengjie Chen_
