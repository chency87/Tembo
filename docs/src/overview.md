# Overview

Tembo is a Rust workspace for turning a vault of Markdown notes and related assets into:

- relational tables you can query with SQL
- a browsable knowledge UI and preview server
- structured diagnostics for graph and content issues

DataFusion is the primary query layer for the indexed tables and external datasets. Today, Tembo is strongest on Markdown-first indexing, wikilink resolution, SQL querying, incremental parse/render reuse, the built-in knowledge-server UI, and normalized knowledge tables compiled from vault-native session history. Published-site search is still deferred work.

The workspace is split into:

- `crates/tembo-core`: scanner, resolver, renderer, diagnostics, Arrow projection, and query engine
- `crates/tembo-cli`: command-line wrapper over `tembo-core`

Tembo currently scans:

- Markdown notes
- image files
- PDF files

Unsupported files are skipped and reported as diagnostics.

## Architecture

```
┌─────────────────────────────────────────────────────────────────────────┐
│                           YOUR VAULT                                    │
│                                                                         │
│   notes/                    sessions/                    assets/          │
│   ├── meeting.md           ├── planning/                ├── diagram.png  │
│   ├── project.md          │   ├── index.md             └── chart.pdf    │
│   └── ideas/              │   └── messages/                            │
│       └── todo.md             └── 001.md                             │
│                                                                         │
└─────────────────────────────────────────────────────────────────────────┘
                                    │
                                    ▼
┌─────────────────────────────────────────────────────────────────────────┐
│                          TEMBO CORE                                     │
│                                                                         │
│   ┌─────────────┐    ┌─────────────┐    ┌─────────────────────────┐   │
│   │   Scanner   │───▶│  Resolver   │───▶│   Query Engine         │   │
│   │             │    │             │    │   (DataFusion)          │   │
│   │ • Walk fs   │    │ • Path look │    │                         │   │
│   │ • Classify  │    │ • Title/ali │    │ • nodes, edges, assets  │   │
│   │ • Parse md  │    │ • Detect    │    │ • SQL queries           │   │
│   │ • Extract   │    │   cycles    │    │ • External joins        │   │
│   └─────────────┘    └─────────────┘    └──────────┬──────────────┘   │
│           │                   │                      │                   │
│           ▼                   ▼                      ▼                   │
│   ┌─────────────┐    ┌─────────────┐    ┌─────────────────────────┐   │
│   │ Build State │    │ Diagnostics │    │   Knowledge Tables       │   │
│   │ (.tembo/    │    │ • Broken   │    │ • documents              │   │
│   │  state.db)  │    │   links    │    │ • all_docs_enriched      │   │
│   │             │    │ • Cycles   │    │ • messages, entities     │   │
│   └─────────────┘    │ • Invalid  │    └─────────────────────────┘   │
│                       └─────────────┘                                   │
│                                                                          │
│           ┌──────────────────────────────────────────┘                  │
│           │                                                           │
│           ▼                                                           │
│   ┌─────────────────────────────────────────────────────────────────┐  │
│   │                         Renderer                                  │  │
│   │                                                                  │  │
│   │   Themes: paper │ midnight │ moss │ custom                       │  │
│   │                                                                  │  │
│   │   ┌────────────────────────────────────────────────────────┐     │  │
│   │   │  page.html template                                    │     │  │
│   │   │  • title, body_html, breadcrumbs, toc, backlinks       │     │  │
│   │   └────────────────────────────────────────────────────────┘     │  │
│   └─────────────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────────┘
                                    │
                    ┌───────────────┼───────────────┐
                    ▼               ▼               ▼
            ┌─────────────┐ ┌─────────────┐ ┌─────────────┐
            │  .tembo/    │ │  .tembo/    │ │  .tembo/    │
            │  site/      │ │  mirror/    │ │  state/     │
            │             │ │             │ │  state.db   │
            │ Static HTML  │ │ Parquet     │ │ SQLite      │
            │ Site        │ │ Knowledge   │ │ Operational │
            │             │ │ Mirror     │ │ State       │
            └─────────────┘ └─────────────┘ └─────────────┘
```

## Core Concepts

### Vault-First Architecture
Tembo treats your Markdown vault as the source of truth. All knowledge originates as Markdown files in your vault, and Tembo creates derived views (tables, UI, diagnostics) without modifying your source files.

### Incremental Processing
Through build state persistence in `.tembo/state/state.db`, Tembo avoids reprocessing unchanged files, making repeated operations fast and efficient.

### Unified Knowledge Surface
Tembo combines wiki-style Markdown notes with session-based knowledge (conversations, meetings, etc.) into a single queryable surface through SQL.

### Diagnostics-First Approach
Issues like broken links, ambiguous references, and cycles are reported as structured diagnostics rather than silently ignored, helping you maintain a healthy knowledge vault.

## Typical Workflows

### Exploration
1. Scan your vault: `tembo index ./vault`
2. Inspect the schema: `tembo inspect ./vault tables`
3. Query your knowledge: `tembo query ./vault --sql "SELECT path, title FROM nodes"`

### Knowledge Authoring
1. Create or edit Markdown files in your vault
2. Run `tembo index` to update the knowledge surface
3. Use `tembo query` to explore relationships and patterns

### Session Knowledge
1. Add conversational knowledge with `tembo session append`
2. Review proposed changes via the knowledge review queue
3. Query session content alongside your wiki knowledge

### Publishing
1. Generate static HTML: `tembo render ./vault`
2. Preview locally: `tembo serve ./vault`
3. Deploy the generated site to any static web host

## Workflow Diagram

```
                              ┌─────────────┐
                              │   tembo     │
                              │     new     │
                              └──────┬──────┘
                                     │ create vault skeleton
                                     ▼
┌────────────────────────────────────────────────────────────────────────┐
│   WRITE                                                               │
│                                                                        │
│   You write Markdown files in your vault                               │
│   - notes/meeting.md                                                  │
│   - sessions/planning/index.md                                         │
│                                                                        │
└────────────────────────────────────────────────────────────────────────┘
                                     │
                                     ▼
                              ┌─────────────┐
                              │   tembo     │
                              │   index     │
                              └──────┬──────┘
                                     │ scan, parse, resolve
                                     ▼
┌────────────────────────────────────────────────────────────────────────┐
│   QUERY                                                               │
│                                                                        │
│   ┌──────────────────────────────────────────────────────────────┐   │
│   │  tembo query --sql "SELECT * FROM nodes JOIN edges ON ..."   │   │
│   └──────────────────────────────────────────────────────────────┘   │
│                                     │                                 │
│                                     ▼                                 │
│   ┌──────────────────────────────────────────────────────────────┐   │
│   │                    DataFusion Engine                         │   │
│   │                                                               │   │
│   │   nodes ──┐       messages ──┐       external ─────────────┐ │   │
│   │           │                 │                              │ │   │
│   │   edges ──┼──▶ JOINs ──────┼──▶ all_docs ──────────────┐ │ │   │
│   │           │                 │                            │ │ │   │
│   │   assets ─┘                 └──▶ component_evidence ───┘ │ │   │
│   │                                       ▲                   │ │   │
│   └───────────────────────────────────────┼───────────────────┘   │
│                                             │                       │
│                                             ▼                       │
│                                    knowledge_review_queue             │
│                                                                        │
└────────────────────────────────────────────────────────────────────────┘
                                     │
                                     ▼
┌────────────────────────────────────────────────────────────────────────┐
│   RENDER                                                              │
│                                                                        │
│   ┌─────────────┐     ┌─────────────┐     ┌─────────────────────┐   │
│   │   tembo     │────▶│  Renderer  │────▶│   .tembo/site/      │   │
│   │   render   │     │            │     │                     │   │
│   └─────────────┘     └─────────────┘     │   notes/meeting.html│   │
│                                           │   index.html        │   │
│                                           │   _tembo/styles.css│   │
│                                           └─────────────────────┘   │
└────────────────────────────────────────────────────────────────────────┘
                                     │
                                     ▼
┌────────────────────────────────────────────────────────────────────────┐
│   SERVE                                                               │
│                                                                        │
│   ┌─────────────┐                              ┌─────────────────┐   │
│   │   tembo     │──────── serve ───────────────▶│  Browser        │   │
│   │   serve    │                              │                 │   │
│   └─────────────┘                              └─────────────────┘   │
│                                                                        │
└────────────────────────────────────────────────────────────────────────┘
```

## Agent Workflow

Tembo is designed to be agent-friendly. Agents can query, author, and manage knowledge through a well-defined interface.

### Agent Querying Knowledge

Agents query the knowledge base using SQL through the `query` command:

```bash
# Find all documents mentioning a specific entity
tembo query ./vault --sql "
  SELECT path, doc_type, knowledge_type, entity 
  FROM all_docs_enriched 
  WHERE entity = 'Q3 Release'
"

# Explore relationships between concepts
tembo query ./vault --sql "
  SELECT n.path, n.title, e.raw_target as linked_to
  FROM nodes n
  JOIN edges e ON n.path = e.source_path
  WHERE n.title LIKE '%architecture%'
"

# Check for knowledge gaps
tembo query ./vault --sql "
  SELECT path, title FROM nodes
  WHERE entity_type = 'Note'
  AND title NOT IN (SELECT DISTINCT entity FROM all_doc_entities)
"
```

### Agent Authoring Knowledge

Agents add knowledge through structured session writes:

```bash
# Append a finding from research
tembo session append ./vault \
  --session-id research-2024 \
  --speaker agent \
  --role assistant \
  --text "The new caching strategy reduced latency by 40%" \
  --component-type finding \
  --entity "caching strategy" \
  --event "latency optimization"

# Record a decision with rationale
tembo session append ./vault \
  --session-id design-review \
  --speaker agent \
  --role assistant \
  --text "Chose event sourcing for audit trail requirements" \
  --component-type decision \
  --entity "event sourcing" \
  --reason "audit trail, temporal queries"
```

This creates editable Markdown files in `sessions/<session_id>/` that both humans and agents can review.

### Agent Conflict Resolution

Tembo detects potential conflicts when new knowledge overlaps with existing knowledge:

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                        KNOWLEDGE UPDATE FLOW                                 │
│                                                                              │
│   Agent writes new knowledge                                                  │
│   ┌─────────────────────────────────────────────────────────────────────┐   │
│   │  tembo session append --session-id research --text "..."          │   │
│   └─────────────────────────────────────────────────────────────────────┘   │
│                                    │                                         │
│                                    ▼                                         │
│   ┌─────────────────────────────────────────────────────────────────────┐   │
│   │                    Write to Vault                                     │   │
│   │                                                                       │   │
│   │   sessions/research/messages/042.md                                  │   │
│   │   ─────────────────────────────────────                              │   │
│   │   doc_type: session_message                                          │   │
│   │   knowledge_type: memory                                             │   │
│   │   entities: [caching strategy, latency]                             │   │
│   │   events: [latency optimization]                                     │   │
│   └─────────────────────────────────────────────────────────────────────┘   │
│                                    │                                         │
│                                    ▼                                         │
│   ┌─────────────────────────────────────────────────────────────────────┐   │
│   │              DataFusion Overlap Detection                             │   │
│   │                                                                       │   │
│   │   NEW message entities ──────┬──────▶ existing docs entities       │   │
│   │   [caching strategy, latency] │         [caching strategy]          │   │
│   │                                │                                       │   │
│   │   NEW message events ─────────┴──────▶ existing docs events         │   │
│   │   [latency optimization]                [latency optimization]       │   │
│   └─────────────────────────────────────────────────────────────────────┘   │
│                                    │                                         │
│                                    ▼                                         │
│   ┌─────────────────────────────────────────────────────────────────────┐   │
│   │                  Proposal Generation                                  │   │
│   │                                                                       │   │
│   │   If overlap found:                                                   │   │
│   │   ┌─────────────────────────────────────────────────────────────┐   │   │
│   │   │  knowledge_review_queue                                       │   │   │
│   │   │  ────────────────────                                          │   │   │
│   │   │  proposal_id: prop-042                                         │   │   │
│   │   │  status: review_required                                      │   │   │
│   │   │  candidate_path: sessions/research/messages/042.md            │   │   │
│   │   │  conflict_kind: entity_overlap                                 │   │   │
│   │   │  overlap_docs: notes/performance.md                           │   │   │
│   │   └─────────────────────────────────────────────────────────────┘   │   │
│   │                                                                       │   │
│   │   If no overlap:                                                     │   │
│   │   ┌─────────────────────────────────────────────────────────────┐   │   │
│   │   │  knowledge_review_queue                                       │   │   │
│   │   │  ────────────────────                                          │   │   │
│   │   │  proposal_id: prop-043                                         │   │   │
│   │   │  status: recorded                                             │   │   │
│   │   └─────────────────────────────────────────────────────────────┘   │   │
│   └─────────────────────────────────────────────────────────────────────┘   │
│                                    │                                         │
│                                    ▼                                         │
│   ┌─────────────────────────────────────────────────────────────────────┐   │
│   │                    Human/Agent Review                                │   │
│   │                                                                       │   │
│   │   Query review queue:                                                 │   │
│   │   SELECT * FROM knowledge_review_queue WHERE status = 'review_required'   │
│   │                                                                       │   │
│   │   Options:                                                            │   │
│   │   • Merge overlapping knowledge                                        │   │
│   │   • Keep both, link related                                          │   │
│   │   • Archive conflicting entry                                         │   │
│   └─────────────────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────────────────┘
```

### External System Integration

Tembo can join vault knowledge with external datasets:

```bash
# Register external project tracking data
tembo query ./vault \
  --dataset name=projects,format=csv,path=./projects.csv \
  --dataset name=issues,format=json,path=./issues.json \
  --sql "
    SELECT 
      n.path as note_path,
      n.title,
      p.project_name,
      p.status,
      i.issue_count
    FROM nodes n
    JOIN projects p ON n.title = p.note_title
    JOIN issues i ON p.project_id = i.project_id
    WHERE n.entity_type = 'Note'
  "
```

### Agent Discovery Patterns

Agents can discover knowledge using Tembo's introspection:

```bash
# Discover what tables exist
tembo inspect ./vault tables

# Discover schema for a specific table
tembo inspect ./vault columns --table all_docs_enriched

# Discover relationships
tembo query ./vault --sql "
  SELECT 
    tc.table_name,
    tc.column_name,
    tc.data_type
  FROM tembo_columns tc
  WHERE tc.table_name IN ('nodes', 'edges', 'documents')
  ORDER BY tc.table_name, tc.ordinal_position
"
```

## Key Strengths

- **Markdown Native**: Works directly with your existing Markdown files
- **SQL Powerful**: Complex queries and joins across your knowledge graph
- **Incremental Fast**: Only processes what changed since last run
- **Diagnostic Rich**: Proactively identifies knowledge quality issues
- **Session Aware**: Treats conversational knowledge as first-class citizens
- **Extensible Design**: Clean separation between scanning, resolving, rendering, and querying

For the workflow-first operating guide, start with [Using Tembo](./using-tembo.md).

See the top-level `README.md` for the canonical quickstart and command examples.