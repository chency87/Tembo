# Using Tembo

This page is the practical operating guide for Tembo. Use it when you want to know:

- which command to run
- which table or view to query
- which surface is the right default for a task

For full schema detail, see [Query Model](./query-model.md). For full flag and config detail, see [CLI And Config](./cli-and-config.md).

## Mental Model

Tembo has four user-facing layers:

1. Vault source files  
   Markdown under the vault is the source of truth.

2. CLI operations  
   You use `new`, `index`, `render`, `serve`, `ingest append`, `session append`, `agent run session-to-wiki`, and `query` to work with the vault.

3. Query surface  
   DataFusion exposes relational tables and views such as `nodes`, `documents`, `messages`, `all_docs`, and `knowledge_review_queue`.

4. Web UI  
   `render` builds the site and `serve` previews it locally.

If you keep that model in mind, the product is simple:
- write or update knowledge as Markdown
- use SQL to inspect or retrieve it
- use render/serve to browse it

If you do not know what Tembo currently exposes, start with introspection instead of guessing:

```bash
cargo run -p tembo-cli -- inspect ./vault tables
```

```bash
cargo run -p tembo-cli -- inspect ./vault views
```

```bash
cargo run -p tembo-cli -- inspect ./vault columns --table documents
```

## Which Command To Run

Use `tembo new` when you need a fresh vault.

Use `tembo index` when you want diagnostics and an updated index state without rendering.

Use `tembo render` when you want static HTML output.

Use `tembo serve` when you want the preview server. It runs the same index and render pipeline first.

Use `tembo ingest append` when you want to push a natural-language turn into Tembo and immediately retrieve related context from current knowledge.

Use `tembo session append` when you want to add session-backed memory into the vault under `sessions/<session_id>/`.

Use `tembo agent run session-to-wiki` when you want Tembo to compact review candidates into draft refinement proposals.

Use `tembo query` when you want to inspect or join the knowledge surface with SQL.

Use `tembo inspect` when you want to discover the live schema surface without writing SQL first.

## Which Table Or View To Query

Use `nodes` when you want the raw scanned-file layer.

Typical questions:
- which files exist
- what titles and tags were parsed
- what raw metadata or body text was indexed

Example:

```sql
SELECT path, title, entity_type
FROM nodes
ORDER BY path;
```

Use `documents` when you want the main Markdown-backed knowledge layer.

Typical questions:
- what durable knowledge documents exist
- what kind of knowledge is this file
- which session messages became knowledge documents

Example:

```sql
SELECT path, doc_type, knowledge_type, status
FROM documents
ORDER BY path;
```

Use `all_docs` when you want a count-safe document list.

Typical questions:
- list documents
- filter by type or source layer
- count documents safely

Example:

```sql
SELECT knowledge_type, COUNT(*) AS doc_count
FROM all_docs
GROUP BY knowledge_type
ORDER BY knowledge_type;
```

Use `all_docs_enriched` when you want discovery by entity or event.

Typical questions:
- what mentions `LSM-Tree`
- what references the board dinner
- which documents share an entity

This view can duplicate documents, so use it for filtering, not counting.

Example:

```sql
SELECT path, doc_type, entity, event
FROM all_docs_enriched
WHERE entity = 'LSM-Tree'
ORDER BY COALESCE(timestamp_ts, updated_at_ts) DESC;
```

Use `messages`, `session_context`, and `component_evidence` when you want session history.

Typical questions:
- what happened in a session
- what did a specific speaker say
- which extracted component is supported by which message

Examples:

```sql
SELECT session_id, turn_index, speaker, text
FROM messages
ORDER BY session_id, turn_index;
```

```sql
SELECT component_type, speaker, raw_message_id, text
FROM component_evidence
WHERE dialogue_id = 'demo-chat'
ORDER BY raw_message_id;
```

Use `knowledge_review_queue` when you want to review new knowledge proposals.

Typical questions:
- which session writes need review
- which existing documents overlap the new knowledge
- which proposal was only recorded versus flagged for review

Example:

```sql
SELECT proposal_id, status, source_document_path, candidate_path, conflict_kind
FROM knowledge_review_queue
ORDER BY created_at_unix_nanos DESC, candidate_path;
```

Use `ingest_events` when you want the raw conversational event stream before or alongside materialization into session Markdown.

Use `wal_operations`, `wal_documents`, and `wal_effects` when you want the downstream mutation lineage.

Agent-authored draft refinement proposals currently use `proposal_kind = 'agent_session_to_wiki_compaction'`.

## Common Workflows

### Inspect The Vault

```bash
cargo run -p tembo-cli -- index ./vault
```

```bash
cargo run -p tembo-cli -- inspect ./vault tables
```

Then query:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, title, entity_type FROM nodes ORDER BY path"
```

### Query Durable Knowledge

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, doc_type, knowledge_type FROM documents ORDER BY path"
```

### Find Knowledge By Entity Or Event

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, entity, event FROM all_docs_enriched WHERE entity = 'LSM-Tree'"
```

### Ingest A Natural-Language Turn

```bash
cargo run -p tembo-cli -- ingest append ./vault \
  --session-id board-dinner \
  --speaker Caroline \
  --role user \
  --text "What do we already know about LSM-Tree from the board dinner?"
```

Then inspect the raw event log:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT ingest_id, session_id, status, materialized_message_path FROM ingest_events ORDER BY created_at_unix_nanos DESC"
```

### Run The First Refinement Job

```bash
cargo run -p tembo-cli -- agent run session-to-wiki ./vault
```

Provider overrides are available when you need to route the same job through a different backend:

```bash
cargo run -p tembo-cli -- agent run session-to-wiki ./vault \
  --provider openai-compatible \
  --model gpt-4o-mini \
  --base-url https://api.openai.com/v1 \
  --api-key-env OPENAI_API_KEY
```

Then inspect the generated drafts:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT proposal_id, proposal_kind, status, source_document_path, target_path FROM knowledge_proposals WHERE proposal_kind = 'agent_session_to_wiki_compaction' ORDER BY created_at_unix_nanos DESC"
```

### Add Session Memory Directly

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

Then verify it:

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT path, doc_type, knowledge_type FROM documents WHERE path LIKE 'sessions/board-dinner/%' ORDER BY path"
```

### Review Proposed Knowledge

```bash
cargo run -p tembo-cli -- query ./vault \
  --sql "SELECT proposal_id, status, source_document_path, candidate_path, conflict_kind FROM knowledge_review_queue ORDER BY created_at_unix_nanos DESC"
```

`recorded` means Tembo stored the new knowledge write but did not find overlap candidates.

`review_required` means Tembo found overlap candidates through shared entities or events. This is a review queue, not full contradiction proof.

### Render Or Preview

```bash
cargo run -p tembo-cli -- render ./vault
```

```bash
cargo run -p tembo-cli -- serve ./vault
```

## Safe Defaults

If you are not sure where to start:

- use `tembo inspect tables` to discover the live surface
- start with `documents` for durable knowledge
- use `all_docs_enriched` for entity/event discovery
- use `messages` for transcript-style session inspection
- use `ingest_events` when you need the raw conversational ingress stream
- use `knowledge_review_queue` for update review
- use `tembo serve` when you want to browse instead of query

That set covers most normal user and agent workflows without dropping into lower-level internals first.
