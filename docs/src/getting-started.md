# Getting Started

This guide walks you through setting up Tembo and using its core features.

## Prerequisites

- Rust 1.85+ and Cargo installed
- A text editor for Markdown files
- Basic familiarity with SQL (helpful but not required)

## Build And Test

From the repository root:

```bash
cargo test
```

This runs all unit and integration tests. A clean test run confirms your environment is set up correctly.

## Create A Vault

```bash
cargo run -p tembo-cli -- new ./vault
```

This creates a starter vault with:

```
vault/
├── .tembo/
│   ├── config.toml           # Site and theme configuration
│   ├── site-overrides.css    # Custom CSS overrides
│   └── themes/
│       └── starter/
│           ├── theme.toml   # Theme metadata
│           ├── layouts/
│           │   └── page.html # Page template
│           └── static/
│               └── css/
│                   └── main.css
├── index.md                  # Home page
└── SUMMARY.md                # Navigation structure
```

## Index A Vault

```bash
cargo run -p tembo-cli -- index ./vault
```

This scans the vault, registers the current logical tables, runs integrity checks, emits diagnostics on stderr as JSON lines, and prints a summary like:

```text
indexed nodes=... edges=... assets=... added=... changed=... unchanged=... deleted=... reused=...
```

**Stats explained:**
- `nodes`: Number of Markdown files indexed
- `edges`: Number of wikilinks extracted
- `assets`: Number of images/PDFs indexed
- `added`: New files since last scan
- `changed`: Modified files since last scan
- `unchanged`: Files identical to last scan
- `deleted`: Files removed since last scan
- `reused`: Unchanged files with cached parse results

From the vault root, the vault path is optional:

```bash
cd ./vault
cargo run -p tembo-cli -- index
```

## Render The Knowledge UI

```bash
cargo run -p tembo-cli -- render ./vault
```

Rendered notes become `.html` files under paths that mirror the vault. Referenced assets are copied into the output tree. By default, Tembo writes the site under `<vault>/.tembo/site`.

**Incremental rendering:**
Tembo persists state in `.tembo/state/state.db`. On later runs:
- Unchanged files reuse cached parse results
- Unchanged rendered output is not rewritten
- Only changed notes or backlink-dependent notes are processed
- The full knowledge query surface is mirrored under `.tembo/mirror/` as Parquet datasets

## Themes

Tembo supports built-in themes and custom vault-local themes.

### Built-in Themes

```bash
cargo run -p tembo-cli -- render ./vault --theme paper   # Light theme
cargo run -p tembo-cli -- render ./vault --theme midnight # Dark theme
cargo run -p tembo-cli -- render ./vault --theme moss     # Green accent theme
```

### Custom Themes

Create a theme at `.tembo/themes/<name>/`:

```
.tembo/themes/my-theme/
├── theme.toml
├── layouts/
│   └── page.html
└── static/
    └── css/
        └── main.css
```

Activate with `--theme my-theme`.

### Custom CSS

Override theme styles without creating a full theme:

```bash
cargo run -p tembo-cli -- render ./vault --css ./.tembo/site-overrides.css
```

## Preview The Site

```bash
cargo run -p tembo-cli -- serve ./vault
```

`serve` runs the same index and render pipeline first, then hosts the emitted output tree. From the vault root, Tembo renders into `.tembo/site` and binds the preview server to `127.0.0.1:3000` by default:

```bash
cd ./vault
cargo run -p tembo-cli -- serve
```

**Serve features:**
- Extensionless URL support (e.g., `/notes/meeting` serves `notes/meeting.html`)
- Root redirect to `index.html` or first rendered page
- Custom host/port binding: `--host 0.0.0.0 --port 4312`

## Run SQL

Tembo exposes your vault as queryable SQL tables.

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, title, entity_type FROM nodes ORDER BY path"
```

The query command prints a DataFusion pretty table for the result set.

### Core Tables

```sql
-- All files in your vault
SELECT path, title FROM nodes;

-- All wikilinks and their targets
SELECT source_path, target_path FROM edges;

-- Files linking to a specific note
SELECT source_path, raw_target FROM edges WHERE target_path = 'notes/meeting.md';
```

### Knowledge Tables

When you have session data:

```sql
-- All messages in a session
SELECT session_id, speaker, text FROM messages ORDER BY turn_index;

-- Component evidence for a message
SELECT component_type, text FROM component_evidence WHERE dialogue_id = 'demo-chat';
```

### External Datasets

Join vault data with external files:

```bash
cargo run -p tembo-cli -- query ./vault \
  --dataset name=projects,format=csv,path=./projects.csv \
  --sql "SELECT n.path, p.team FROM nodes n JOIN projects p ON n.title = p.note_title"
```

## Session Memory

Primary natural-language entrypoint:

```bash
cargo run -p tembo-cli -- ingest append ./vault \
  --session-id board-dinner \
  --speaker Caroline \
  --role user \
  --text "What do we already know about LSM-Tree from the board dinner?"
```

This does three things in one path:
- appends the raw turn to the ingestion WAL in `.tembo/state/state.db`
- queries current Tembo knowledge and returns related context
- materializes the turn into session-backed Markdown knowledge

Lower-level deterministic session materialization is still available with `session append`.

Add conversational knowledge to your vault:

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

This creates Markdown files under `sessions/<session_id>/` with structured frontmatter.

**Review proposals:**

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT proposal_id, status, candidate_path FROM knowledge_review_queue"
```

- `recorded`: New knowledge stored, no overlaps found
- `review_required`: Overlap candidates detected via shared entities/events

**Inspect WAL state:**

```bash
cargo run -p tembo-cli -- inspect ./vault tables
```

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT ingest_id, session_id, status, materialized_message_path FROM ingest_events ORDER BY created_at_unix_nanos DESC"
```

## Strict Mode

Fail commands when diagnostics are emitted:

```bash
cargo run -p tembo-cli -- --strict index ./vault
```

Override strict mode:

```bash
cargo run -p tembo-cli -- --no-strict index ./vault
```

## Troubleshooting

### Diagnostics showing broken links

Check the stderr output for diagnostic details:

```bash
cargo run -p tembo-cli -- index ./vault 2>&1 | jq
```

### Query returning empty results

1. Ensure the vault is indexed: `tembo index ./vault`
2. Check table names: `tembo inspect ./vault tables`
3. Verify data exists: `SELECT COUNT(*) FROM nodes`

### Rendered site missing pages

1. Check that source files are in the vault root or subdirectories
2. Ensure files aren't in `.tembo/` (reserved directory)
3. Verify files have `.md` extension

### Slow indexing on large vaults

Tembo uses incremental scanning. On second runs, only changed files are reprocessed. If slowness persists, check for:
- Very large files (>1MB each)
- Excessive wikilinks per file
- Files in deeply nested directories

For more details on Tembo's internals, see [Architecture And Roadmap](./architecture-and-roadmap.md).
