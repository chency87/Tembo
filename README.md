# tembo

Tembo is a Rust workspace for turning a vault into a queryable knowledge server: it indexes notes and assets into DataFusion-backed tables, renders a browsable web UI, and answers structured questions with SQL.

Current live behavior:

- scans Markdown, PDF, and image files while respecting `.gitignore`
- reuses cached parse results for unchanged supported files across runs
- projects vault content into `nodes`, `edges`, `assets`, and unified `documents` tables
- resolves wikilinks with path-first lookup plus title/alias fallback
- renders Markdown notes into a themed knowledge UI with navigation, backlinks, and responsive layouts
- skips unchanged page rewrites while rerendering pages whose content, backlinks, or render inputs changed
- copies referenced assets into the output tree
- emits structured diagnostics for broken links, ambiguous links, cycles, unsupported files, orphaned assets, and invalid model entities
- supports joins against external CSV, JSON, and Parquet datasets in the same query session

Incremental parse/render reuse is now built in through SQLite-backed operational state under `.tembo/state/state.db`, while DataFusion remains the main query layer for vault and knowledge tables. The full knowledge query surface is also persisted under `.tembo/mirror/` as a Parquet mirror, and query startup rebuilds that mirror when it is missing or stale so stale "ghost" documents are not served silently. Published-site search is still future work.

Tembo also has a unified update layer for Markdown-backed knowledge writes. The vault remains the source of truth, SQLite journals update operations in `.tembo/state/state.db`, and successful knowledge writes invalidate the Parquet mirror so the next query rebuilds from the updated vault instead of serving stale rows.
On top of that, Tembo now creates review proposals for session-backed knowledge writes and detects overlap candidates against existing knowledge through DataFusion joins. Those proposal rows are exposed back through the normal query surface.
Tembo also supports an ingestion WAL: natural-language turns are appended to SQLite first, used immediately for retrieval against current knowledge, and then materialized into session-backed Markdown knowledge.

## Workspace

- `Cargo.toml`: workspace manifest
- `crates/tembo-core`: indexing, rendering, diagnostics, and query engine
- `crates/tembo-cli`: CLI wrapper over `tembo-core`
- `crates/tembo-agent`: orchestration layer for refinement jobs above `tembo-core`
- `docs/`: concise human-facing reference notes
- `.agents/`: project memory for plans, learnings, and agent workflow rules

## Getting Started

Rust 1.85+ with Cargo is assumed.

```bash
cargo test
```

Create a vault template:

```bash
cargo run -p tembo-cli -- new ./vault
```

This creates a starter vault with `.tembo/config.toml`, `.tembo/site-overrides.css`, `.tembo/themes/starter/`, `index.md`, and `SUMMARY.md`.

Index the vault and emit diagnostics:

```bash
cargo run -p tembo-cli -- index ./vault
```

Render the knowledge UI:

```bash
cargo run -p tembo-cli -- render ./vault
```

When you run from the vault root, the vault path defaults to `.` and render output defaults to `.tembo/site`:

```bash
cd ./vault
cargo run -p tembo-cli -- render
```

Render and preview the site locally:

```bash
cargo run -p tembo-cli -- serve ./vault
```

Bind the preview server explicitly when working in a remote workspace:

```bash
cargo run -p tembo-cli -- serve ./vault --host 0.0.0.0 --port 4312
```

Pick a theme by name and layer custom CSS overrides:

```bash
cargo run -p tembo-cli -- render ./vault --theme moss --css ./.tembo/site-overrides.css
```

Or select a vault-local theme by name:

```bash
cargo run -p tembo-cli -- render ./vault --theme starter
```

Set vault-level defaults in `.tembo/config.toml`:

```toml
strict = true

[site]
title = "My Knowledge Garden"

[theme]
name = "moss"

[agent.provider]
kind = "deterministic"

[knowledge]
default_knowledge_type = "wiki"

[knowledge.doc_types.session]
knowledge_type = "memory"

[knowledge.doc_types.session_message]
knowledge_type = "memory"

[knowledge.doc_types.research_note]
knowledge_type = "wiki"

[render]
css = ".tembo/site-overrides.css"
```

Tembo loads `~/.tembo/config.toml` first, then `./vault/.tembo/config.toml` for `index`, `render`, `serve`, and `query`. Vault settings override global settings, and CLI flags still override file-backed defaults.

Run SQL against the indexed tables:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, title, entity_type FROM nodes ORDER BY path"
```

Inspect the live schema surface:

```bash
cargo run -p tembo-cli -- inspect ./vault tables
```

```bash
cargo run -p tembo-cli -- inspect ./vault columns --table documents
```

From the vault root, the vault path can be omitted:

```bash
cd ./vault
cargo run -p tembo-cli -- query --sql "SELECT path, title FROM nodes ORDER BY path"
```

Join vault tables with an external dataset:

```bash
cargo run -p tembo-cli -- query ./vault \
  --dataset name=people,format=csv,path=./people.csv \
  --sql "SELECT n.path, p.team FROM nodes n JOIN people p ON n.title = p.note_title"
```

Use `--strict` to make any emitted diagnostic fail the command.

Ingest a natural-language turn through the WAL and get immediate context back:

```bash
cargo run -p tembo-cli -- ingest append ./vault \
  --session-id board-dinner \
  --speaker Caroline \
  --role user \
  --text "What do we already know about LSM-Tree from the board dinner?"
```

Append session history into the vault:

```bash
cargo run -p tembo-cli -- session append ./vault \
  --session-id board-dinner \
  --speaker Caroline \
  --role user \
  --text "Caroline attended the board dinner in March." \
  --component-type fact \
  --entity Caroline \
  --event "board dinner"
```

This write goes through Tembo's unified update layer. The generated session Markdown uses shared knowledge fields such as `doc_type`, `knowledge_type`, `entities`, and `events`, with defaults resolved from `[knowledge]` config, and the knowledge mirror is invalidated automatically.

The append command also creates a proposal record. If the new message overlaps existing non-memory knowledge by shared entities or events, the proposal is marked `review_required` and appears in the review queue:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT proposal_id, status, candidate_path, conflict_kind FROM knowledge_review_queue ORDER BY created_at_unix_nanos DESC"
```

Run the first refinement job to compact those review candidates into agent-authored draft proposals:

```bash
cargo run -p tembo-cli -- agent run session-to-wiki ./vault
```

Switch the synthesis adapter explicitly when needed:

```bash
cargo run -p tembo-cli -- agent run session-to-wiki ./vault \
  --provider openai-compatible \
  --model gpt-4o-mini \
  --base-url https://api.openai.com/v1 \
  --api-key-env OPENAI_API_KEY
```

Those Markdown files are compiled automatically into queryable knowledge tables:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT session_id, speaker, text FROM messages ORDER BY session_id, turn_index"
```

Cross-source discovery also works through the unified document views:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, doc_type, knowledge_type, entity FROM all_docs_enriched WHERE entity = 'LSM-Tree' ORDER BY COALESCE(timestamp_ts, updated_at_ts) DESC"
```

## Current Data Model

- `nodes`: one row per scanned file, including note metadata and Markdown body text for notes
- `edges`: one row per extracted wikilink, including resolved target path when available
- `assets`: one row per binary asset, including file size plus reserved image/PDF metadata fields
- `documents`: canonical document projection for Markdown-backed durable knowledge
- `document_entities`, `document_events`, `document_time_spans`, `document_tags`, `document_sources`: normalized semantic side tables shared by wiki and session knowledge
- `backlinks`: SQL view over resolved `edges`
- knowledge tables compiled from vault-native session history, including `dialogues`, `sessions`, `messages`, `message_components`, `entities`, `events`, `participants`, `time_spans`, `source_support`, `benchmark_questions`, and `benchmark_evidence`
- derived knowledge views, including `all_docs`, `all_docs_enriched`, `all_doc_entities`, `all_doc_events`, `session_context`, `component_evidence`, and `event_context`
- operational review tables and view:
  - `knowledge_proposals`
  - `proposal_conflicts`
  - `knowledge_review_queue`
- ingestion and mutation WAL tables:
  - `ingest_events`
  - `wal_operations`
  - `wal_documents`
  - `wal_effects`
- agent-authored draft refinement proposals:
  - `proposal_kind = 'agent_session_to_wiki_compaction'`
  - `wal_operations.source = 'agent'`

Implementation notes:

- the `metadata` column is stored as JSON text in the current Arrow table
- image/PDF metadata columns exist in schema but are not populated yet
- incremental build state is persisted in `.tembo/state/state.db`
- the unified knowledge query surface, including session/evidence tables, is mirrored under `.tembo/mirror/` as Parquet datasets

## Current Rendering Rules

- Markdown notes render to `.html` paths that mirror the vault structure
- resolved note links become internal HTML links
- resolved image embeds render to `<img>` tags
- broken or ambiguous wikilinks remain visible in HTML and still emit diagnostics
- render output can use either a built-in theme or a custom theme directory; custom themes use `.tembo/themes/<name>/layouts/` plus `.tembo/themes/<name>/static/`
- render output still supports optional custom CSS layered after the active theme stylesheet
- `serve` reuses that rendered output tree and serves extensionless note paths by falling back to `.html`
- Tembo reserves `.tembo/` for config and generated support files, so that directory is skipped during indexing

## Current Behavior Notes

- Markdown notes are the most complete ingestion/render path today
- path matches win before title or alias lookup, including extensionless targets such as `folder/note`
- integrity checks currently add diagnostics for orphaned assets and `Model` notes missing `version` metadata

## Docs

- [docs/README.md](/workspaces/tembo/docs/README.md): docs index
- [docs/src/using-tembo.md](/workspaces/tembo/docs/src/using-tembo.md): workflow-first guide to querying knowledge and operating the vault
- [docs/plans/tembo_srd.md](/workspaces/tembo/docs/plans/tembo_srd.md): current architecture and roadmap summary
