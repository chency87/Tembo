# Unified Knowledge Schema

Tembo should treat curated wiki files and session-derived memory files as one knowledge system, not two separate storage models.

## Goal

Compile both sources into one shared relational layer so DataFusion can answer cross-source questions directly.

Example:

```sql
SELECT *
FROM all_docs_enriched
WHERE entity = 'LSM-Tree'
ORDER BY COALESCE(timestamp_ts, updated_at_ts) DESC;
```

## Source Types

### Wiki Knowledge
Curated global Markdown files that change infrequently.

Typical locations:
- `wiki/entities/`
- `wiki/concepts/`
- `wiki/analyses/`

### User Memory
Markdown files generated or maintained from session history.

Typical locations:
- `sessions/<session_id>/index.md`
- `sessions/<session_id>/messages/*.md`

Both source types should use the same shared metadata fields where possible.

## Type System

Tembo should keep the schema fixed, but the knowledge taxonomy extensible.

That means:
- `doc_type` stays a stable column
- `knowledge_type` stays a stable column
- their values should come from frontmatter and optional vault config
- Tembo should not hard-code the full set of allowed values in Rust

Example config:

```toml
[knowledge]
default_knowledge_type = "wiki"

[knowledge.types.wiki]
label = "Wiki Knowledge"

[knowledge.types.memory]
label = "User Memory"

[knowledge.doc_types.concept]
knowledge_type = "wiki"

[knowledge.doc_types.research_note]
knowledge_type = "wiki"

[knowledge.doc_types.session_message]
knowledge_type = "memory"
```

This lets users extend the ontology without waiting for a Tembo release.

## Canonical Tables

### `documents`
The shared base table for durable Markdown knowledge.

Columns:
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
- `metadata_json`

## Storage Strategy

Tembo should use two different persistence layers for different workloads.

### SQLite: Mutable operational state
Use SQLite for:
- scan cache
- dirty detection
- incremental bookkeeping
- render state

### Parquet: Query-serving knowledge mirror
Use Parquet for:
- `documents`
- `document_entities`
- `document_events`
- `document_time_spans`
- `document_tags`
- `document_sources`
- session extension tables that are queried analytically

Reason:
- SQLite is better for frequent small updates.
- Parquet is better for large analytical reads through DataFusion.
- At 100k+ files, cold-start cost is dominated by filesystem I/O on many Markdown files, not by SQL execution.
- A Parquet mirror lets DataFusion read a small number of columnar datasets with predicate pushdown instead of reopening the full vault.

`knowledge_type` distinguishes the origin:
- `wiki`
- `memory`
- `derived`

`doc_type` distinguishes the shape:
- `entity`
- `concept`
- `analysis`
- `session`
- `session_message`
- `note`
- `index`
- `log`

Those values are examples, not a closed enum. Vaults should be able to define additional types.

### `document_entities`
Normalized entity mentions for both wiki and memory docs.

Columns:
- `document_entity_id`
- `document_id`
- `entity_id`
- `entity_name`
- `canonical_entity_id`
- `alias_of_entity_id`
- `mention_role`
- `confidence`

### `document_events`
Normalized event mentions for both wiki and memory docs.

Columns:
- `document_event_id`
- `document_id`
- `event_id`
- `event_name`
- `event_role`
- `confidence`

### `document_time_spans`
Normalized time anchors for both wiki and memory docs.

Columns:
- `document_time_span_id`
- `document_id`
- `time_span_id`
- `label`
- `start_ts`
- `end_ts`
- `granularity`

### `document_tags`
Normalized tags for both wiki and memory docs.

### `document_sources`
Provenance rows that point from a document to supporting sources.

## Session-Specific Extension Tables

The shared schema should not erase session structure. Keep these additional tables:

- `sessions`
- `session_messages`
- `document_components`

These preserve:
- turn order
- speaker and role
- component-level evidence
- session-local context

## Shared Frontmatter Contract

Use the same field names across wiki and memory notes when the meaning is shared.

Preferred shared fields:
- `title`
- `doc_type`
- `knowledge_type`
- `status`
- `summary`
- `entities`
- `events`
- `tags`
- `timestamp`
- `updated_at`
- `source_refs`
- `confidence`

Session-only extensions:
- `session_id`
- `message_id`
- `speaker`
- `role`
- `turn_index`
- `component_type`

## Views

### `all_docs`
Count-safe base view across all durable Markdown knowledge.

Suggested shape:

```sql
SELECT *
FROM documents;
```

### `all_docs_enriched`
Discovery-flat view for cross-source filtering.

This view may duplicate documents if a document mentions multiple entities or events. It is meant for filtering and evidence discovery, not counting.

Suggested shape:

```sql
SELECT d.document_id,
       d.path,
       d.title,
       d.doc_type,
       d.knowledge_type,
       d.status,
       d.summary,
       d.timestamp_ts,
       d.updated_at_ts,
       d.session_id,
       d.message_id,
       de.entity_name AS entity,
       COALESCE(de.canonical_entity_id, de.entity_id) AS resolved_entity_id,
       ev.event_name AS event
FROM documents d
LEFT JOIN document_entities de ON d.document_id = de.document_id
LEFT JOIN document_events ev ON d.document_id = ev.document_id;
```

### Compatibility Views

Existing surfaces should remain available:
- `pages`
- `messages`

These should become views over the unified schema instead of separate primary models.

## Why This Shape

- One base document table keeps wiki and memory joinable.
- Side tables keep entities, events, and time queryable without scanning JSON blobs.
- Canonicalization hooks in `document_entities` give Tembo a place to unify aliases like `LSM-Tree`, `LSM Tree`, and `Log-Structured Merge Tree`.
- Session-specific tables preserve turn order and evidence structure.
- DataFusion can optimize joins over stable row/column contracts.
- Parquet mirrors avoid the small-file cold-start bottleneck that would come from rereading the full Markdown vault on every query process start.
- User-defined type values keep Tembo general-purpose instead of forcing one built-in ontology.

## Performance Direction

The unified schema must reuse Tembo's existing incremental pipeline.

Rules:
- use the existing scanner/build-state dirty checks
- only reproject documents whose `content_hash` changed
- parallelize CPU-bound document normalization with Rayon
- do not introduce a second full-vault reprojection pass
- serve query tables from Parquet mirrors, not fresh in-memory rebuilds from raw Markdown

## Migration Direction

1. Add `documents` and normalized side tables.
2. Persist them into Parquet mirror datasets under `.tembo/mirror/`.
3. Compile both `wiki/` and `sessions/` Markdown into those mirrored tables incrementally.
4. Rebuild `pages` and `messages` as compatibility views.
5. Add config-backed type registries and preserve unknown values.
6. Update starter content and session append workflows to emit the shared frontmatter fields.
