# Query Model

Tembo projects vault content into core logical tables and views, and it also compiles vault-native session history into additional knowledge tables.

If you want the practical “which table should I use?” guide, start with [Using Tembo](./using-tembo.md). This page is the lower-level schema reference.

If you want the live schema instead of static docs, use:

```bash
cargo run -p tembo-cli -- inspect ./vault tables
```

or query:

```sql
SELECT table_name, source, description
FROM tembo_tables
ORDER BY table_name;
```

## `nodes`

One row per scanned file.

Important columns:

- `path`
- `title`
- `mime_type`
- `entity_type`
- `content_hash`
- `tags`
- `aliases`
- `date`
- `metadata`
- `references`
- `content_raw`

Notes:

- `tags`, `aliases`, and `references` are Arrow list columns
- `date` is an Arrow `Date32`
- `metadata` is stored as JSON text
- `content_raw` is populated for Markdown notes

## `edges`

One row per extracted wikilink.

Columns:

- `source_path`
- `target_path`
- `raw_target`
- `link_type`
- `is_broken`
- `ambiguous`

Resolver behavior today:

- path matches win first
- extensionless path lookups such as `folder/note` are supported
- title and alias fallback happens only when no direct path match exists
- unresolved links produce broken-link diagnostics
- multi-match fallbacks produce ambiguous-link diagnostics

## `assets`

One row per binary asset.

Columns:

- `path`
- `mime_type`
- `file_size_bytes`
- `img_width`
- `img_height`
- `pdf_page_count`
- `pdf_title`
- `exif_created`

The asset metadata columns already exist in the schema, but the scanner currently leaves them as `NULL`.

## `backlinks`

Tembo registers a SQL view over resolved edges:

```sql
SELECT target_path, source_path, raw_target
FROM edges
WHERE target_path IS NOT NULL
```

This keeps backlinks queryable without duplicating data in a separate stored table.

## `documents`

Tembo projects Markdown-backed durable knowledge into a unified `documents` table.

Important columns:

- `document_id`
- `path`
- `title`
- `doc_type`
- `knowledge_type`
- `source_layer`
- `status`
- `summary`
- `content_hash`
- `timestamp_ts`
- `updated_at_ts`
- `confidence`
- `session_id`
- `message_id`

This is the primary document surface for both wiki and session-backed knowledge.

## Ingestion And WAL Tables

Tembo now exposes the raw ingestion and mutation journal surfaces:

- `ingest_events`
- `wal_operations`
- `wal_documents`
- `wal_effects`

Use `ingest_events` when you want the raw natural-language event stream before or alongside materialization into session Markdown.

Use `wal_*` tables when you want the downstream operational lineage: which mutation ran, which documents it touched, and which effects it produced.

Important lineage columns:

- `wal_operations.source`
- `wal_operations.source_ingest_id`

`source_ingest_id` lets you join a materialized mutation back to the raw ingest event without parsing JSON payloads.

## Knowledge Tables

When session history exists under `sessions/<session_id>/`, Tembo registers additional tables:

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

Tembo also exposes derived views:

- `all_docs`
- `all_docs_enriched`
- `all_doc_entities`
- `all_doc_events`
- `session_context`
- `component_evidence`
- `event_context`

This keeps session-history retrieval on structured joins and component evidence before raw note expansion.

## Introspection Tables

Tembo also exposes metadata about its own query surface:

- `tembo_tables`
- `tembo_columns`
- `tembo_views`

Example:

```sql
SELECT object_name, column_name, data_type
FROM tembo_columns
WHERE object_name = 'documents'
ORDER BY ordinal_position;
```

Important id semantics:

- `dialogues.dialogue_id` currently matches the session id
- `messages.message_id` is globally unique and scoped as `<session_id>::<raw_message_id>`
- `messages.raw_message_id` preserves the source-local id, for example `001`
- `messages.source_path` points to the backing Markdown file

Example:

```sql
SELECT component_type, speaker, dialogue_id, raw_message_id
FROM component_evidence
WHERE dialogue_id = 'demo-chat' AND raw_message_id = '001'
```
