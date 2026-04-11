# Tembo Refinement Layer

## Recommendation

Tembo should add an agent layer above `tembo-core`, but only as an orchestration layer.

It should not become:
- a second source of truth
- a replacement for DataFusion
- a place where correctness-critical knowledge rules live without review

The right shape is:

- `tembo-core`
  - source-of-truth scanning
  - unified update layer
  - proposal generation
  - query engine
  - mirror management
  - deterministic conflict-candidate detection

- `tembo-agent`
  - orchestration
  - background refinement jobs
  - context assembly for external reasoning
  - KCP drafting
  - compaction-style knowledge synthesis
  - optional dashboards and automation

That separation keeps the product honest:
- `tembo-core` owns truth, persistence boundaries, and query semantics
- the agent layer only proposes refinements and automation on top of that substrate

## Why Tembo Should Add This Layer

Tembo already has most of the core substrate needed for refinement:

- vault Markdown as the source of truth
- SQLite as the operational control plane
- Parquet as the query-serving mirror
- DataFusion as the query and verification engine
- a unified update layer
- a proposal review queue

What is still missing is the long-running orchestrator that can:

- find fragmented session knowledge
- group related evidence
- produce draft refinements
- submit those refinements back through Tembo's proposal/update path

That is a real product gap. So yes, Tembo should add the layer.

## Why It Must Sit Above `tembo-core`

The current architecture already established the right boundaries:

- durable knowledge lives in the vault
- mutable operational state lives in SQLite
- query-serving reads come from the Parquet mirror
- overlap detection and verification are DataFusion work

If an agent layer is pushed down into `tembo-core`, two bad things happen:

1. core correctness becomes dependent on model behavior
2. orchestration logic and deterministic engine logic get mixed together

That would make the system harder to test, harder to trust, and harder to keep fast.

So the design rule is:

`tembo-core` must stay deterministic and engine-like.  
`tembo-agent` can be heuristic and model-assisted.

## Proposed Architecture

## 1. Knowledge Change Proposals stay first-class

Tembo should keep the KCP idea, but align it with the system we already have.

A KCP should not be the source of truth. It should be a proposal artifact attached to an update operation.

Tembo should support:

- operational proposal rows in SQLite
- optional Markdown proposal artifacts under `proposals/`
- queryable proposal and conflict views

A KCP should contain:

- target document path
- proposed action
  - refine, merge, supersede, summarize
- evidence refs
- overlap/conflict report
- confidence
- proposed patch or replacement content

## 1.5. Tembo needs two WAL layers

The current design has an update journal in SQLite, but refinement and memory ingestion need a clearer split.

Tembo should define two WAL layers:

- an ingestion WAL for raw session turns
- a mutation WAL for downstream system effects

Both should live in SQLite under:

- `.tembo/state/state.db`

### Ingestion WAL

This is the append-only raw conversation stream.

It should contain rows such as:

- `ingest_events`
  - `ingest_id`
  - `session_id`
  - `turn_id`
  - `source`
    - `user`, `agent`, `system`
  - `speaker`
  - `role`
  - `timestamp`
  - `raw_text`
  - `attachments_json`
  - `status`
    - `pending`, `materialized`, `failed`
  - `materialized_message_path`
  - `error_message`

This WAL is the source event log for memory ingestion.

### Mutation WAL

This is the downstream operational journal.

It should contain rows such as:

- `wal_operations`
  - `wal_id`
  - `operation_id`
  - `operation_kind`
  - `status`
  - `requested_at_unix_nanos`
  - `applied_at_unix_nanos`
  - `source`
    - `cli`, `agent`, `system`, `ingest`
  - `payload_json`
  - `error_message`

- `wal_documents`
  - `wal_id`
  - `document_path`
  - `document_kind`
  - `change_kind`
    - `create`, `update`, `delete`
  - `content_hash_before`
  - `content_hash_after`

- `wal_effects`
  - `wal_id`
  - `effect_kind`
    - `mirror_invalidated`, `proposal_created`, `render_stale`
  - `effect_payload_json`

### Processing model

These WAL layers should be processed in order:

1. ingestion
   - append raw natural-language turn to `ingest_events`
   - treat that same event as an immediate retrieval/query trigger
   - return related context from Tembo knowledge surfaces
   - asynchronously materialize the turn into session Markdown and structured tables

2. mutation
   - append mutation WAL rows for created or updated documents
   - append effect rows
   - mark operation applied or failed

3. core maintenance path
   - scanner and mirror logic consume the resulting source changes
   - render path reacts to stale outputs
   - proposal generation attaches to the same operation lineage

4. agent/orchestrator path
   - `tembo-agent` reads both the ingestion WAL and mutation WAL to find new candidate work
   - it does not treat the WAL as truth
   - it uses the WAL as trigger, replay, and audit surface

### Retrieval on ingest

This is the new rule the plan must make explicit:

When a user submits natural language into the ingestion WAL, Tembo should not wait for full materialization before being useful.

Each new ingest event should immediately drive:

- a structured retrieval query over current knowledge
- session-local context lookup
- cross-session memory lookup
- wiki/document lookup
- optional proposal/review context lookup

So one incoming turn has two products:

1. an append to the ingestion WAL
2. a retrieval response assembled from Tembo's current knowledge base

That makes Tembo behave like a knowledge engine, not just a background ingester.

### Why this matters

Without this boundary:
- the agent layer will poll the whole vault inefficiently
- render and theme changes will have no explicit mutation lineage
- future background refinement jobs will invent their own state tracking
- conversational input will not have a clean path from raw turn to retrieval to durable memory

The WAL is the missing trigger plane between:
- knowledge writes
- mirror invalidation
- render invalidation
- refinement jobs

## 2. The refinement layer is an orchestrator, not a database

`tembo-agent` should:

- poll or subscribe to new `messages`, `documents`, and `knowledge_review_queue`
- group candidate material by entity, event, topic, or target document
- prepare structured context with DataFusion queries
- call an external reasoner only after the context is bounded
- emit proposed refinements back into Tembo as KCPs

The agent does not write directly to wiki truth pages.

It should primarily consume:
- the ingestion WAL
- the mutation WAL
- proposal queues
- queryable knowledge tables

It should not wake up by rescanning the vault blindly if the WAL can tell it what changed.

## 3. Compaction is the right mental model

The strongest idea in the draft is the compactor.

Session-backed memory is high-volume and fragmented.
Wiki knowledge should be lower-volume and more stable.

So the refinement agent should act like a compactor:

- input:
  - fragmented session messages
  - existing wiki pages
  - proposal queue state
- output:
  - synthesized KCPs
  - optional derived summary documents

This maps well to Tembo's actual architecture.

## 4. Conflict detection stays in `tembo-core`

The agent may suggest refinements, but conflict detection must stay anchored in deterministic query logic.

Near term:
- overlap-based review detection remains the live behavior

Later:
- claim-level contradiction checks can be added in `tembo-core`

The agent may call into those checks, but should not own them.

## 4.5. Render and theme changes also need WAL coverage

Your concern about render and theme updates is correct.

Tembo should treat these as first-class operations too:

- `render_theme_update`
- `render_page_template_update`
- `document_render_rebuild`

These do not change durable knowledge truth, but they do change:
- output invalidation
- preview correctness
- operational auditability

So they belong in the WAL, even if they do not create KCPs.

## 5. The external reasoner should be replaceable

The draft names Rig. That may be fine as an implementation option, but it should not become the architectural center.

The better contract is:

- `tembo-agent` owns an internal orchestration interface
- LLM providers sit behind a replaceable adapter

That avoids locking the whole system to one framework too early.

## What Tembo Should Not Do

Tembo should not:

- let the agent overwrite wiki truth directly
- store durable knowledge in the orchestrator instead of the vault
- put model-dependent logic in `tembo-core`
- present overlap detection as true contradiction proof
- build the refinement layer before the proposal and schema boundaries are strong enough
- leave the WAL implicit while adding background jobs
- force conversational input to wait on full materialization before retrieval

## Conflicts With The LLM Wiki Model

Tembo still has real differences from the LLM Wiki document, and the plan should state them explicitly.

### Conflict 1: where truth lives

LLM Wiki leans toward a wiki-managed knowledge layer plus supporting logs.

Tembo's rule is stricter:
- vault Markdown is the durable source of truth
- SQLite WAL and proposal rows are operational state

Resolution:
- keep durable knowledge in the vault
- use the ingestion WAL as raw event history
- use the mutation WAL as trigger, journal, and audit plane

### Conflict 2: append-only memory vs relational engine

LLM Wiki is comfortable with file-first synthesis and later interpretation.

Tembo is DataFusion-centered, so it needs:
- normalized tables
- deterministic joins
- queryable evidence surfaces

Resolution:
- file outputs are still important, but every important refinement artifact must project back into queryable tables

### Conflict 3: contradiction semantics

LLM Wiki language can imply stronger truth arbitration than Tembo currently supports.

Tembo today only has:
- overlap-based candidate detection
- proposal review

Resolution:
- keep the plan explicit that contradiction proof is future work
- treat current review status as overlap-driven, not truth-complete

### Conflict 4: background compaction trigger model

LLM Wiki suggests a compactor concept but does not define a strict mutation trigger plane.

Tembo needs one because it has:
- mirror invalidation
- render invalidation
- proposal generation
- future agent jobs

Resolution:
- define the ingestion WAL plus mutation WAL as the common trigger plane

### Conflict 4.5: immediate answer path

LLM Wiki does not strongly separate:
- raw turn ingestion
- immediate retrieval response
- later durable refinement

Tembo needs all three.

Resolution:
- each natural-language turn should first enter the ingestion WAL
- then immediately trigger retrieval against current knowledge
- then later flow into materialization and refinement

### Conflict 5: orchestration framework coupling

The draft named Rig too early.

Resolution:
- define a provider adapter first
- choose Rig later as one implementation if it still fits

## Phased Direction

### Phase 1: Strengthen core refinement substrate

Inside `tembo-core`:

- extend KCP/proposal schema
- define and expose the ingestion WAL schema
- define and expose the mutation WAL schema
- add explicit proposal artifact support
- add stronger evidence packaging
- add target-document and action semantics

### Phase 2: Add `crates/tembo-agent`

This crate should:

- watch proposal-worthy session activity
- query Tembo for evidence bundles
- draft KCP content through a provider adapter
- submit proposals back through the unified update layer

### Phase 3: Add refinement jobs

Examples:

- session-to-wiki compaction
- entity rollups
- event summaries
- duplicate-note consolidation suggestions

### Phase 4: Add review UX

Examples:

- CLI review commands
- web review queue
- side-by-side diffs
- approve / reject / edit flows

## Bottom Line

Tembo should add the layer.

But it should add it as:
- an orchestrator crate above `tembo-core`
- using `tembo-core` as the deterministic knowledge engine
- producing proposals, not silently mutating truth

That is the version of the idea that fits Tembo's actual design and keeps the system fast, auditable, and correct.
