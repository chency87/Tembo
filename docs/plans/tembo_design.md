# Tembo Unified Update Layer

## Goal

Tembo should not treat knowledge updates as ad hoc file writes. It needs one controlled write path that keeps four layers coherent:

1. vault Markdown as the source of truth
2. SQLite as mutable operational state
3. Parquet as the query-serving knowledge mirror
4. DataFusion as the execution and verification layer

## Review Of The High-Level Idea

The original draft had the right direction:
- Tembo should refine knowledge, not just log it
- wiki knowledge and session memory should share one write path
- SQLite is a good ACID control plane
- Parquet is the right read plane for DataFusion at large vault scale

But the write path must fit Tembo's actual architecture:
- the vault, not SQLite, is the durable knowledge store
- background conversion should end in Markdown documents under the vault
- mirror invalidation and rebuild are mandatory to avoid ghost rows
- proposal/commit logic should sit on top of the write layer, not replace it

## Applied Architecture

### Source Of Truth

All durable knowledge lives as Markdown in the vault:
- `wiki/`
- `sessions/<session_id>/`
- future `derived/`

### Operational State

SQLite under `.tembo/state/state.db` stores:
- scan cache
- render state
- mirror freshness metadata
- update operation journal

### Query Mirror

Parquet under `.tembo/mirror/` stores the query-serving knowledge tables:
- `documents`
- semantic side tables
- session/evidence tables

### Query Execution

DataFusion reads the Parquet mirror and exposes the query surface:
- `documents`
- `all_docs`
- `all_docs_enriched`
- session/evidence views

## Unified Update Pipeline

Every Markdown-backed knowledge write should follow one pipeline:

1. accept a structured update request
2. record a pending operation in SQLite
3. write the target Markdown files into the vault
4. record touched documents in SQLite
5. invalidate the Parquet mirror freshness record
6. let the next query/index/render rebuild from the updated vault

This gives Tembo:
- an auditable operation log
- one place to add validation later
- one place to add proposal/commit workflows later
- no hidden secondary knowledge store

## First Production Slice

The first practical operation is:
- `append_session_message`

That operation should:
- create `sessions/<session_id>/index.md` when missing
- create the next `sessions/<session_id>/messages/<n>.md`
- write shared frontmatter fields such as `doc_type`, `knowledge_type`, `entities`, and `events`
- record the operation in SQLite
- invalidate the knowledge mirror

## Future Layers

Once the write boundary exists, Tembo can add:
- `upsert_document`
- `apply_document_patch`
- proposal/commit review flows
- contradiction checks using DataFusion joins before promotion
- background compaction and promotion workflows

## Design Rule

Tembo should have one write path, but not one storage layer:
- Markdown is the truth
- SQLite is the journal and control plane
- Parquet is the query mirror
- DataFusion is the execution layer
