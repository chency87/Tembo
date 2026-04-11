# CLI And Config

Tembo exposes eight command entrypoints:

```bash
tembo new <path>
tembo index [vault]
tembo render [vault] [--output <dir>]
tembo serve [vault] [--output <dir>]
tembo ingest append [vault] --session-id <id> --speaker <name> --role <role> --text "<text>"
tembo session append [vault] --session-id <id> --speaker <name> --role <role> --text "<text>"
tembo agent run session-to-wiki [vault] [--provider <kind>] [--model <id>] [--base-url <url>] [--api-key-env <var>]
tembo inspect [vault] <tables|views|columns|schema>
tembo query [vault] --sql "<query>"
```

When running from the workspace, invoke them through Cargo:

```bash
cargo run -p tembo-cli -- <command> ...
```

For the workflow-first guide to which command and query surface to use, see [Using Tembo](./using-tembo.md).

## `new`

Create a new vault skeleton:

```bash
cargo run -p tembo-cli -- new ./vault
```

This creates:

- `./vault/.tembo/config.toml`
- `./vault/.tembo/site-overrides.css`
- `./vault/.tembo/themes/starter/theme.toml`
- `./vault/.tembo/themes/starter/static/css/main.css`
- `./vault/.tembo/themes/starter/layouts/page.html`
- `./vault/index.md`
- `./vault/SUMMARY.md`

The starter config can also carry a `[knowledge]` section for vault-defined `doc_type` and `knowledge_type` values.

## Global Flags

- `--strict`: fail the command when any diagnostic is emitted
- `--no-strict`: explicitly disable strict mode for the current invocation

These flags apply before the subcommand name:

```bash
cargo run -p tembo-cli -- --strict render ./vault --output ./site
```

## `render`

The render command supports named themes, explicit custom theme directories, and a custom CSS override:

```bash
cargo run -p tembo-cli -- render ./vault \
  --theme moss \
  --css ./.tembo/site-overrides.css
```

```bash
cargo run -p tembo-cli -- render ./vault \
  --theme starter
```

From the vault root, both the vault path and output path are optional. Tembo writes to `.tembo/site` by default:

```bash
cd ./vault
cargo run -p tembo-cli -- render
```

Tembo stores incremental build state in `.tembo/state/state.db`. On later runs, unchanged supported files reuse cached parse results, unchanged rendered output is not rewritten, stale output for deleted notes or assets is removed automatically, and unchanged state rows are not rewritten. Tembo also keeps a Parquet knowledge mirror under `.tembo/mirror/` for the full knowledge query surface and rebuilds it when it is missing or stale.

Current built-in theme names:

- `paper`
- `midnight`
- `moss`

`--theme <name>` accepts either a built-in theme name such as `moss` or a vault-local theme name such as `starter`.

Tembo always writes the active theme assets into the output tree. The preferred theme layout is:

```text
themes/<name>/
  theme.toml
  layouts/
    page.html
  static/
    css/main.css
```

Activate a vault-local theme with:

```toml
[theme]
name = "starter"
```

Select a built-in theme the same way:

```toml
[theme]
name = "moss"
```

Tembo also supports explicit `render.theme_dir` as an override. A custom theme directory may include:

- `layouts/page.html`: optional custom page shell template
- `static/css/main.css`: required theme stylesheet entrypoint
- additional files under `static/` for emitted assets
- `theme.toml`: optional metadata file

Supported runtime template variables:

- `page.title`
- `page.body_html`
- `page.breadcrumbs`
- `page.toc`
- `page.backlinks`
- `page.site_nav`
- `page.stylesheet_links_html`
- `site.title`
- `site.base_url`
- `site.language`
- `site.params`

When `--css` is supplied, that file is copied into the output and linked after the theme stylesheet so it can still override theme rules.

## `serve`

The serve command reuses the normal render pipeline, writes the site to the chosen output directory, and then hosts that directory with a small local HTTP server:

```bash
cargo run -p tembo-cli -- serve ./vault \
  --theme moss \
  --css ./.tembo/site-overrides.css
```

From the vault root, `tembo serve` renders into `.tembo/site` and starts the preview server without any extra path flags:

```bash
cd ./vault
cargo run -p tembo-cli -- serve
```

By default the preview server binds to `127.0.0.1:3000`. Override the bind address when you need browser access from a remote workspace:

```bash
cargo run -p tembo-cli -- serve ./vault \
  --host 0.0.0.0 \
  --port 4312
```

Serve behavior:

- serves files from the rendered output tree only
- runs the same incremental index + render pipeline before the server starts
- maps `/` to `index.html` when present
- redirects `/` to the first rendered HTML page when `index.html` is missing, so relative stylesheet and asset links still resolve correctly
- falls back from extensionless note paths such as `/notes/alpha` to `/notes/alpha.html`
- preserves emitted theme and custom CSS asset paths unchanged

## Session-Backed Query Surface

The query command can register external datasets in the same DataFusion session:

```bash
cargo run -p tembo-cli -- query ./vault \
  --dataset name=people,format=csv,path=./people.csv \
  --sql "SELECT n.path, p.team FROM nodes n JOIN people p ON n.title = p.note_title"
```

From the vault root, the vault path is optional:

```bash
cd ./vault
cargo run -p tembo-cli -- query --sql "SELECT path, title FROM nodes ORDER BY path"
```

Supported external dataset formats:

- `csv`
- `json`
- `parquet`

Each `--dataset` value must use:

```text
name=<table_name>,format=<csv|json|parquet>,path=<file_path>
```

## `inspect`

Tembo exposes an introspection surface for the live schema:

```bash
cargo run -p tembo-cli -- inspect ./vault tables
```

```bash
cargo run -p tembo-cli -- inspect ./vault views
```

```bash
cargo run -p tembo-cli -- inspect ./vault columns --table documents
```

```bash
cargo run -p tembo-cli -- inspect ./vault schema all_docs
```

These commands are backed by queryable metadata tables:

- `tembo_tables`
- `tembo_columns`
- `tembo_views`

So users can either use the CLI or query the same metadata directly with SQL.

## `session append`

`session append` is the lower-level deterministic materialization path.

Tembo writes session history into vault-managed Markdown files:

```bash
cargo run -p tembo-cli -- session append ./vault \
  --session-id demo-chat \
  --speaker alice \
  --role user \
  --text "Alice attended the board dinner in March." \
  --component-type fact \
  --entity Alice \
  --event "board dinner"
```

This creates or updates:

- `sessions/demo-chat/index.md`
- `sessions/demo-chat/messages/001.md`

The generated message file keeps the session history editable by users or agents.

Tembo writes shared knowledge fields into those files:

- `doc_type`
- `knowledge_type`
- `entities`
- `events`

That keeps session memory aligned with the same schema surface used by other Markdown-backed knowledge.

This command now runs through Tembo's unified update layer:
- the vault Markdown files are written first
- `.tembo/state/state.db` records an `append_session_message` operation plus the touched document paths
- the Parquet knowledge mirror under `.tembo/mirror/` is invalidated so the next query rebuilds from the updated vault

After the write succeeds, Tembo also creates a knowledge proposal:
- if no overlap candidates are found, the proposal status is `recorded`
- if existing non-memory knowledge shares entities or events with the new message, the status is `review_required`

The CLI prints:
- update operation id
- proposal id
- proposal status
- primary written message path

## `ingest append`

`ingest append` is the primary natural-language entrypoint.

```bash
cargo run -p tembo-cli -- ingest append ./vault \
  --session-id demo-chat \
  --speaker alice \
  --role user \
  --text "What do we already know about LSM-Tree from the board dinner?"
```

This command:
- appends the raw turn to `ingest_events` in SQLite
- retrieves related context from current documents, messages, and review state
- materializes the turn into session-backed Markdown knowledge
- creates follow-on mutation WAL rows and proposals through the normal update path

The command prints:
- `ingest_id`
- `turn_id`
- matching document context
- matching message context
- matching review context
- materialization operation/proposal/path

## `agent run session-to-wiki`

`agent run session-to-wiki` runs the first orchestration job from `tembo-agent`.

```bash
cargo run -p tembo-cli -- agent run session-to-wiki ./vault
```

Optional provider overrides:

- `--provider deterministic`
- `--provider openai-compatible`
- `--model <model-id>`
- `--base-url <url>`
- `--api-key-env <ENV_VAR>`

This job:
- reads WAL-backed review candidates from current Tembo knowledge state
- groups session-backed evidence by source message and target wiki candidate
- synthesizes draft proposals through the configured provider adapter
- records the orchestration step in `wal_operations` with `source = 'agent'`

It does not write wiki truth documents directly.

Config-backed provider selection:

```toml
[agent.provider]
kind = "deterministic"
```

OpenAI-compatible example:

```toml
[agent.provider]
kind = "openai-compatible"
model = "gpt-4o-mini"
base_url = "https://api.openai.com/v1"
api_key_env = "OPENAI_API_KEY"
```

## `query`

Tembo compiles session history files under `sessions/<session_id>/` into queryable tables automatically:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT session_id, speaker, text FROM messages ORDER BY session_id, turn_index"
```

When session files are present, Tembo exposes structured knowledge tables such as `dialogues`, `sessions`, `messages`, `message_components`, `entities`, `events`, `participants`, `time_spans`, `source_support`, `benchmark_questions`, and `benchmark_evidence` in the same query session.

Tembo also exposes the unified document layer:

- `documents`
- `document_entities`
- `document_events`
- `document_time_spans`
- `document_tags`
- `document_sources`
- `all_docs`
- `all_docs_enriched`

`all_docs` stays 1:1 with underlying documents and is safe for counting. `all_docs_enriched` is the flattened discovery view for filtering across entities and events.

The proposal-review surface is also queryable:

- `knowledge_proposals`
- `proposal_conflicts`
- `knowledge_review_queue`

`knowledge_review_queue` joins proposals to their detected overlap candidates. This is a review-candidate surface, not full logical contradiction proof.

The current agent layer adds draft refinement proposals with:

- `proposal_kind = 'agent_session_to_wiki_compaction'`
- `status = 'draft'`

The ingestion and mutation WAL surfaces are also queryable:

- `ingest_events`
- `wal_operations`
- `wal_documents`
- `wal_effects`

Current id semantics:

- `dialogues.dialogue_id` currently matches `sessions.session_id`
- `messages.message_id` is globally unique and scoped as `<session_id>::<raw_message_id>`
- `messages.raw_message_id` preserves the local message file id such as `001`
- `messages.source_path` points back to the Markdown file under `sessions/`

Scoped message example:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT component_type, speaker, dialogue_id, raw_message_id FROM component_evidence WHERE dialogue_id = 'demo-chat' AND raw_message_id = '001'"
```

## Config Files

Tembo automatically loads config files for `index`, `render`, `serve`, and `query` in this order:

1. `~/.tembo/config.toml`
2. `<vault>/.tembo/config.toml`

Later sources override earlier ones field-by-field, and explicit CLI flags override both config files.

Current supported settings:

```toml
strict = true

[site]
title = "My Knowledge Garden"

[theme]
name = "moss"

[knowledge]
default_knowledge_type = "wiki"

[knowledge.types.memory]
label = "User Memory"

[knowledge.doc_types.session]
knowledge_type = "memory"

[knowledge.doc_types.session_message]
knowledge_type = "memory"

[knowledge.doc_types.research_note]
knowledge_type = "wiki"

[render]
css = ".tembo/site-overrides.css"

[markup]
tables = true

[markup.highlight]
theme = "base16-ocean.dark"
css_classes = false
line_numbers = false

[params]
accent_color = "#1B3A5C"
```

Notes:

- `doc_type` and `knowledge_type` are stable query columns.
- Their values are vault-extensible strings, not a closed Rust enum.
- Unknown values are preserved and exposed through SQL.

Tembo still supports an explicit theme-directory override when you need to bypass `theme.name`:

```toml
[render]
theme_dir = ".tembo/themes/starter"
css = ".tembo/site-overrides.css"
```

Notes:

- if `theme.name` matches a built-in theme name, Tembo uses the built-in theme
- if `theme.name` does not match a built-in theme name, Tembo loads `.tembo/themes/<name>/` from the vault root
- if `render.theme_dir` is set, Tembo uses that explicit directory instead of `theme.name`
- relative `css` paths in `<vault>/.tembo/config.toml` resolve from the vault root
- relative `render.theme_dir` paths in `<vault>/.tembo/config.toml` resolve from the vault root
- relative `css` paths in `~/.tembo/config.toml` resolve from `~/.tembo/`
- relative `render.theme_dir` paths in `~/.tembo/config.toml` resolve from `~/.tembo/`
- if neither config file exists, Tembo falls back to defaults: `strict = false`, `theme.name = "default"`
- Tembo reserves `.tembo/` for config and generated support files, so that directory is skipped during indexing
