use crate::arrow::{assets_batch, edges_batch, nodes_batch};
use crate::domain::VaultIndex;
use crate::error::Result;
use crate::ingest::register_ingest_tables;
use crate::knowledge::{
    ensure_unified_knowledge_mirror, project_session_corpus, project_unified_knowledge,
    register_unified_knowledge_mirror,
};
use crate::query::datasets::{ExternalDataset, ExternalDatasetFormat};
use crate::query::integrity::run_integrity_checks;
use crate::query::introspection::{TableMeta, ViewMeta, register_introspection_tables};
use crate::table_provider::TemboTableProvider;
use crate::update::register_proposal_tables;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::arrow::util::pretty::pretty_format_batches;
use datafusion::prelude::{CsvReadOptions, JsonReadOptions, ParquetReadOptions, SessionContext};
use std::sync::Arc;

pub struct QueryEngine {
    context: SessionContext,
    pub index: VaultIndex,
}

pub struct QueryResultSet {
    pub batches: Vec<RecordBatch>,
    pub pretty: String,
}

impl QueryEngine {
    pub async fn try_from_index(
        root: &std::path::Path,
        mut index: VaultIndex,
        datasets: &[ExternalDataset],
    ) -> Result<Self> {
        let context = SessionContext::new();

        let nodes = nodes_batch(&index.nodes)?;
        let edges = edges_batch(&index.edges)?;
        let assets = assets_batch(&index.assets)?;
        let dialogue_corpus = project_session_corpus(&index);
        let unified_knowledge = project_unified_knowledge(&index);
        ensure_unified_knowledge_mirror(root, &index, &unified_knowledge, &dialogue_corpus).await?;

        register_tembo_table(&context, "nodes", nodes)?;
        register_tembo_table(&context, "edges", edges)?;
        register_tembo_table(&context, "assets", assets)?;
        register_unified_knowledge_mirror(&context, root).await?;
        register_ingest_tables(&context, root).await?;
        register_proposal_tables(&context, root).await?;
        for view in view_definitions() {
            context.sql(view.sql).await?;
        }
        register_introspection_tables(&context, &table_definitions(), &view_definitions()).await?;
        index
            .diagnostics
            .extend(run_integrity_checks(&context).await?);

        let engine = Self { context, index };
        engine.register_external_datasets(datasets).await?;
        Ok(engine)
    }

    pub async fn query(&self, sql: &str) -> Result<QueryResultSet> {
        let dataframe = self.context.sql(sql).await?;
        let batches = dataframe.collect().await?;
        let pretty = pretty_format_batches(&batches)?.to_string();
        Ok(QueryResultSet { batches, pretty })
    }

    pub async fn register_external_dataset(&self, dataset: &ExternalDataset) -> Result<()> {
        match dataset.format {
            ExternalDatasetFormat::Csv => {
                self.context
                    .register_csv(&dataset.name, &dataset.path, CsvReadOptions::new())
                    .await?;
            }
            ExternalDatasetFormat::Json => {
                self.context
                    .register_json(&dataset.name, &dataset.path, JsonReadOptions::default())
                    .await?;
            }
            ExternalDatasetFormat::Parquet => {
                self.context
                    .register_parquet(&dataset.name, &dataset.path, ParquetReadOptions::default())
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn register_external_datasets(&self, datasets: &[ExternalDataset]) -> Result<()> {
        for dataset in datasets {
            self.register_external_dataset(dataset).await?;
        }
        Ok(())
    }
}

fn table_definitions<'a>() -> Vec<TableMeta<'a>> {
    vec![
        TableMeta {
            table_name: "nodes",
            object_type: "table",
            source: "index",
            description: "Raw scanned file rows.",
        },
        TableMeta {
            table_name: "edges",
            object_type: "table",
            source: "index",
            description: "Resolved and unresolved wikilinks.",
        },
        TableMeta {
            table_name: "assets",
            object_type: "table",
            source: "index",
            description: "Binary asset rows.",
        },
        TableMeta {
            table_name: "documents",
            object_type: "table",
            source: "mirror",
            description: "Unified durable knowledge documents.",
        },
        TableMeta {
            table_name: "document_entities",
            object_type: "table",
            source: "mirror",
            description: "Normalized document-to-entity edges.",
        },
        TableMeta {
            table_name: "document_events",
            object_type: "table",
            source: "mirror",
            description: "Normalized document-to-event edges.",
        },
        TableMeta {
            table_name: "document_time_spans",
            object_type: "table",
            source: "mirror",
            description: "Normalized document time anchors.",
        },
        TableMeta {
            table_name: "document_tags",
            object_type: "table",
            source: "mirror",
            description: "Normalized document tags.",
        },
        TableMeta {
            table_name: "document_sources",
            object_type: "table",
            source: "mirror",
            description: "Document provenance rows.",
        },
        TableMeta {
            table_name: "dialogues",
            object_type: "table",
            source: "mirror",
            description: "Session dialogue groups.",
        },
        TableMeta {
            table_name: "sessions",
            object_type: "table",
            source: "mirror",
            description: "Session summary rows.",
        },
        TableMeta {
            table_name: "messages",
            object_type: "table",
            source: "mirror",
            description: "Session message rows.",
        },
        TableMeta {
            table_name: "message_components",
            object_type: "table",
            source: "mirror",
            description: "Extracted message components.",
        },
        TableMeta {
            table_name: "entities",
            object_type: "table",
            source: "mirror",
            description: "Canonical entity rows.",
        },
        TableMeta {
            table_name: "aliases",
            object_type: "table",
            source: "mirror",
            description: "Entity alias rows.",
        },
        TableMeta {
            table_name: "events",
            object_type: "table",
            source: "mirror",
            description: "Canonical event rows.",
        },
        TableMeta {
            table_name: "participants",
            object_type: "table",
            source: "mirror",
            description: "Event participant rows.",
        },
        TableMeta {
            table_name: "time_spans",
            object_type: "table",
            source: "mirror",
            description: "Canonical time span rows.",
        },
        TableMeta {
            table_name: "source_support",
            object_type: "table",
            source: "mirror",
            description: "Evidence and support edges.",
        },
        TableMeta {
            table_name: "benchmark_questions",
            object_type: "table",
            source: "mirror",
            description: "Benchmark question rows.",
        },
        TableMeta {
            table_name: "benchmark_evidence",
            object_type: "table",
            source: "mirror",
            description: "Benchmark evidence rows.",
        },
        TableMeta {
            table_name: "knowledge_proposals",
            object_type: "table",
            source: "sqlite",
            description: "Operational proposal rows for knowledge review.",
        },
        TableMeta {
            table_name: "proposal_conflicts",
            object_type: "table",
            source: "sqlite",
            description: "Proposal overlap candidate rows.",
        },
        TableMeta {
            table_name: "ingest_events",
            object_type: "table",
            source: "sqlite",
            description: "Raw session ingestion WAL events.",
        },
        TableMeta {
            table_name: "wal_operations",
            object_type: "table",
            source: "sqlite",
            description: "Mutation WAL operations.",
        },
        TableMeta {
            table_name: "wal_documents",
            object_type: "table",
            source: "sqlite",
            description: "Mutation WAL document rows.",
        },
        TableMeta {
            table_name: "wal_effects",
            object_type: "table",
            source: "sqlite",
            description: "Mutation WAL effect rows.",
        },
        TableMeta {
            table_name: "tembo_tables",
            object_type: "table",
            source: "system",
            description: "Tembo table metadata.",
        },
        TableMeta {
            table_name: "tembo_columns",
            object_type: "table",
            source: "system",
            description: "Tembo column metadata.",
        },
        TableMeta {
            table_name: "tembo_views",
            object_type: "table",
            source: "system",
            description: "Tembo view metadata.",
        },
    ]
}

fn view_definitions<'a>() -> Vec<ViewMeta<'a>> {
    vec![
        ViewMeta {
            view_name: "backlinks",
            sql: "CREATE VIEW backlinks AS SELECT target_path, source_path, raw_target FROM edges WHERE target_path IS NOT NULL",
            description: "Resolved backlinks over edge rows.",
        },
        ViewMeta {
            view_name: "all_docs",
            sql: "CREATE VIEW all_docs AS SELECT document_id, path, title, doc_type, knowledge_type, source_layer, status, summary, content_hash, timestamp_ts, updated_at_ts, confidence, session_id, message_id, metadata_json FROM documents",
            description: "Count-safe unified document list.",
        },
        ViewMeta {
            view_name: "all_docs_enriched",
            sql: "CREATE VIEW all_docs_enriched AS SELECT d.document_id, d.path, d.title, d.doc_type, d.knowledge_type, d.source_layer, d.status, d.summary, d.content_hash, d.timestamp_ts, d.updated_at_ts, d.confidence, d.session_id, d.message_id, de.entity_id, de.entity_name AS entity, COALESCE(de.canonical_entity_id, de.entity_id) AS resolved_entity_id, de.alias_of_entity_id, de.mention_role, ev.event_id, ev.event_name AS event, ev.event_role FROM documents d LEFT JOIN document_entities de ON d.document_id = de.document_id LEFT JOIN document_events ev ON d.document_id = ev.document_id",
            description: "Discovery view across documents, entities, and events.",
        },
        ViewMeta {
            view_name: "all_doc_entities",
            sql: "CREATE VIEW all_doc_entities AS SELECT d.document_id, d.path, d.title, d.doc_type, d.knowledge_type, de.entity_id, de.entity_name, de.canonical_entity_id, de.alias_of_entity_id, de.mention_role, de.confidence FROM documents d JOIN document_entities de ON d.document_id = de.document_id",
            description: "Expanded document-to-entity view.",
        },
        ViewMeta {
            view_name: "all_doc_events",
            sql: "CREATE VIEW all_doc_events AS SELECT d.document_id, d.path, d.title, d.doc_type, d.knowledge_type, ev.event_id, ev.event_name, ev.event_role, ev.confidence FROM documents d JOIN document_events ev ON d.document_id = ev.document_id",
            description: "Expanded document-to-event view.",
        },
        ViewMeta {
            view_name: "session_context",
            sql: "CREATE VIEW session_context AS SELECT s.session_id, s.dialogue_id, s.session_index, s.session_label, s.started_at_raw, s.summary_text, m.message_id, m.raw_message_id, m.source_path, m.turn_index, m.speaker, m.role, m.text FROM sessions s LEFT JOIN messages m ON s.session_id = m.session_id",
            description: "Session rows joined to messages.",
        },
        ViewMeta {
            view_name: "component_evidence",
            sql: "CREATE VIEW component_evidence AS SELECT c.component_id, c.component_type, c.dialogue_id, c.session_id, c.message_id, m.raw_message_id, c.subject_entity_id, c.object_text, c.normalized_value, c.confidence, c.state, m.speaker, m.text, s.source_kind, s.source_id, s.support_role FROM message_components c LEFT JOIN messages m ON c.message_id = m.message_id LEFT JOIN source_support s ON s.target_kind = 'component' AND s.target_id = c.component_id",
            description: "Message components joined to supporting evidence.",
        },
        ViewMeta {
            view_name: "event_context",
            sql: "CREATE VIEW event_context AS SELECT e.event_id, e.event_type, e.canonical_title, e.description, t.label AS time_label, t.start_ts, t.end_ts, p.entity_id, en.canonical_name AS participant_name, p.role, s.source_kind, s.source_id FROM events e LEFT JOIN time_spans t ON e.time_span_id = t.time_span_id LEFT JOIN participants p ON e.event_id = p.event_id LEFT JOIN entities en ON p.entity_id = en.entity_id LEFT JOIN source_support s ON s.target_kind = 'event' AND s.target_id = e.event_id",
            description: "Events joined to time and participants.",
        },
        ViewMeta {
            view_name: "knowledge_review_queue",
            sql: "CREATE VIEW knowledge_review_queue AS SELECT p.proposal_id, p.operation_id, p.proposal_kind, p.status, p.source_document_path, p.target_path, p.summary, p.created_at_unix_nanos, c.candidate_document_id, c.candidate_path, c.conflict_kind, c.shared_entities_json, c.shared_events_json FROM knowledge_proposals p LEFT JOIN proposal_conflicts c ON p.proposal_id = c.proposal_id",
            description: "Proposal review queue with overlap candidates.",
        },
        ViewMeta {
            view_name: "ingest_context",
            sql: "CREATE VIEW ingest_context AS SELECT e.ingest_id, e.session_id, e.turn_id, e.speaker, e.role, e.raw_text, e.status, e.materialized_message_path, w.wal_id, w.operation_kind, w.status AS wal_status FROM ingest_events e LEFT JOIN wal_operations w ON w.source_ingest_id = e.ingest_id",
            description: "Ingest events joined to related mutation lineage.",
        },
    ]
}

fn register_tembo_table(context: &SessionContext, name: &str, batch: RecordBatch) -> Result<()> {
    let provider = TemboTableProvider::new(batch.schema(), vec![vec![batch]])?;
    context.register_table(name, Arc::new(provider))?;
    Ok(())
}
