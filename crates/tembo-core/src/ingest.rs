use crate::build_state::{
    IngestEventState, append_ingest_event, attach_ingest_to_wal, complete_ingest_event,
    fail_ingest_event, load_ingest_events, load_wal_documents, load_wal_effects,
    load_wal_operations,
};
use crate::config::TemboConfig;
use crate::error::Result;
use crate::table_provider::TemboTableProvider;
use crate::update::{AppendSessionMessageRequest, UpdateResult, append_session_message};
use chrono::Utc;
use datafusion::arrow::array::{ArrayRef, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::prelude::SessionContext;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestAppendRequest {
    pub session_id: String,
    pub speaker: String,
    pub role: String,
    pub text: String,
    pub title: Option<String>,
    pub timestamp: Option<String>,
    pub component_type: Option<String>,
    pub entities: Vec<String>,
    pub event: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievalContext {
    pub documents_pretty: String,
    pub messages_pretty: String,
    pub review_pretty: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestResult {
    pub ingest_id: String,
    pub turn_id: String,
    pub retrieval: RetrievalContext,
    pub update: UpdateResult,
}

pub async fn ingest_turn(
    root: &std::path::Path,
    config: &TemboConfig,
    request: &IngestAppendRequest,
) -> Result<IngestResult> {
    let created_at = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let ingest_id = format!("ingest-{created_at}");
    let turn_id = format!("turn-{created_at}");
    append_ingest_event(
        root,
        &IngestEventState {
            ingest_id: ingest_id.clone(),
            session_id: request.session_id.clone(),
            turn_id: turn_id.clone(),
            source: "user".to_string(),
            speaker: request.speaker.clone(),
            role: request.role.clone(),
            timestamp: request.timestamp.clone(),
            raw_text: request.text.clone(),
            attachments_json: "[]".to_string(),
            status: "pending".to_string(),
            materialized_message_path: None,
            error_message: None,
            created_at_unix_nanos: created_at,
        },
    )?;

    let retrieval = build_retrieval_context(root, config, request).await?;
    let update_request = AppendSessionMessageRequest {
        session_id: request.session_id.clone(),
        speaker: request.speaker.clone(),
        role: request.role.clone(),
        text: request.text.clone(),
        title: request.title.clone(),
        timestamp: request.timestamp.clone(),
        component_type: request.component_type.clone(),
        entities: request.entities.clone(),
        event: request.event.clone(),
    };

    match append_session_message(root, config, &update_request).await {
        Ok(update) => {
            attach_ingest_to_wal(root, &update.operation_id, &ingest_id)?;
            let materialized = update
                .written_paths
                .last()
                .map(|path| path.strip_prefix(root).unwrap_or(path))
                .map(|path| path.to_string_lossy().replace('\\', "/"));
            complete_ingest_event(root, &ingest_id, materialized.as_deref())?;
            Ok(IngestResult {
                ingest_id,
                turn_id,
                retrieval,
                update,
            })
        }
        Err(error) => {
            let _ = fail_ingest_event(root, &ingest_id, &error.to_string());
            Err(error)
        }
    }
}

async fn build_retrieval_context(
    root: &std::path::Path,
    config: &TemboConfig,
    request: &IngestAppendRequest,
) -> Result<RetrievalContext> {
    let engine = crate::build_query_engine(root, config).await?;
    let terms = retrieval_terms(request);
    if terms.is_empty() {
        return Ok(RetrievalContext {
            documents_pretty: String::new(),
            messages_pretty: String::new(),
            review_pretty: String::new(),
        });
    }
    let where_clause_docs = like_or_clauses(
        &terms,
        &[
            "LOWER(path)",
            "LOWER(title)",
            "LOWER(summary)",
            "LOWER(metadata_json)",
        ],
    );
    let where_clause_messages = like_or_clauses(
        &terms,
        &["LOWER(text)", "LOWER(speaker)", "LOWER(source_path)"],
    );
    let where_clause_review = like_or_clauses(
        &terms,
        &[
            "LOWER(source_document_path)",
            "LOWER(candidate_path)",
            "LOWER(summary)",
        ],
    );
    let documents_pretty = engine
        .query(&format!(
            "SELECT path, doc_type, knowledge_type, summary \
             FROM all_docs \
             WHERE {where_clause_docs} \
             ORDER BY COALESCE(timestamp_ts, updated_at_ts) DESC NULLS LAST, path \
             LIMIT 5"
        ))
        .await?
        .pretty;
    let messages_pretty = engine
        .query(&format!(
            "SELECT session_id, speaker, text \
             FROM messages \
             WHERE {where_clause_messages} \
             ORDER BY timestamp_ts DESC NULLS LAST, session_id, turn_index \
             LIMIT 5"
        ))
        .await?
        .pretty;
    let review_pretty = engine
        .query(&format!(
            "SELECT proposal_id, status, source_document_path, candidate_path \
             FROM knowledge_review_queue \
             WHERE {where_clause_review} \
             ORDER BY created_at_unix_nanos DESC, candidate_path \
             LIMIT 5"
        ))
        .await?
        .pretty;
    Ok(RetrievalContext {
        documents_pretty,
        messages_pretty,
        review_pretty,
    })
}

fn retrieval_terms(request: &IngestAppendRequest) -> Vec<String> {
    let mut terms = BTreeSet::new();
    for entity in &request.entities {
        let normalized = entity.trim().to_lowercase();
        if !normalized.is_empty() {
            terms.insert(normalized);
        }
    }
    if let Some(event) = &request.event {
        let normalized = event.trim().to_lowercase();
        if !normalized.is_empty() {
            terms.insert(normalized);
        }
    }
    let stopwords: HashSet<&str> = [
        "the", "and", "that", "with", "from", "this", "have", "will", "your", "they", "into",
        "about", "after", "before", "there", "their", "what", "when", "where", "which", "alice",
    ]
    .into_iter()
    .collect();
    for token in request
        .text
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .map(|token| token.trim().to_lowercase())
        .filter(|token| token.len() >= 4)
    {
        if !stopwords.contains(token.as_str()) {
            terms.insert(token);
        }
        if terms.len() >= 6 {
            break;
        }
    }
    terms.into_iter().collect()
}

fn like_or_clauses(terms: &[String], columns: &[&str]) -> String {
    terms
        .iter()
        .map(|term| {
            let escaped = term.replace('\'', "''");
            format!(
                "({})",
                columns
                    .iter()
                    .map(|column| format!("{column} LIKE '%{escaped}%'"))
                    .collect::<Vec<_>>()
                    .join(" OR ")
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ")
}

pub(crate) async fn register_ingest_tables(
    context: &SessionContext,
    root: &std::path::Path,
) -> Result<()> {
    let ingest_events = load_ingest_events(root)?;
    let wal_operations = load_wal_operations(root)?;
    let wal_documents = load_wal_documents(root)?;
    let wal_effects = load_wal_effects(root)?;
    context.register_table(
        "ingest_events",
        Arc::new(TemboTableProvider::new(
            ingest_events_batch(&ingest_events)?.schema(),
            vec![vec![ingest_events_batch(&ingest_events)?]],
        )?),
    )?;
    context.register_table(
        "wal_operations",
        Arc::new(TemboTableProvider::new(
            wal_operations_batch(&wal_operations)?.schema(),
            vec![vec![wal_operations_batch(&wal_operations)?]],
        )?),
    )?;
    context.register_table(
        "wal_documents",
        Arc::new(TemboTableProvider::new(
            wal_documents_batch(&wal_documents)?.schema(),
            vec![vec![wal_documents_batch(&wal_documents)?]],
        )?),
    )?;
    context.register_table(
        "wal_effects",
        Arc::new(TemboTableProvider::new(
            wal_effects_batch(&wal_effects)?.schema(),
            vec![vec![wal_effects_batch(&wal_effects)?]],
        )?),
    )?;
    Ok(())
}

fn ingest_events_batch(rows: &[IngestEventState]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("ingest_id", DataType::Utf8, false),
        Field::new("session_id", DataType::Utf8, false),
        Field::new("turn_id", DataType::Utf8, false),
        Field::new("source", DataType::Utf8, false),
        Field::new("speaker", DataType::Utf8, false),
        Field::new("role", DataType::Utf8, false),
        Field::new("timestamp", DataType::Utf8, true),
        Field::new("raw_text", DataType::Utf8, false),
        Field::new("attachments_json", DataType::Utf8, false),
        Field::new("status", DataType::Utf8, false),
        Field::new("materialized_message_path", DataType::Utf8, true),
        Field::new("error_message", DataType::Utf8, true),
        Field::new("created_at_unix_nanos", DataType::Int64, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.ingest_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.session_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.turn_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.source.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.speaker.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.role.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.timestamp.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.raw_text.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.attachments_json.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.status.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.materialized_message_path.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.error_message.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|row| row.created_at_unix_nanos)
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn wal_operations_batch(rows: &[crate::build_state::WalOperationState]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("wal_id", DataType::Utf8, false),
        Field::new("operation_id", DataType::Utf8, false),
        Field::new("operation_kind", DataType::Utf8, false),
        Field::new("status", DataType::Utf8, false),
        Field::new("source", DataType::Utf8, false),
        Field::new("source_ingest_id", DataType::Utf8, true),
        Field::new("requested_at_unix_nanos", DataType::Int64, false),
        Field::new("applied_at_unix_nanos", DataType::Int64, true),
        Field::new("payload_json", DataType::Utf8, false),
        Field::new("error_message", DataType::Utf8, true),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.wal_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.operation_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.operation_kind.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.status.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.source.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.source_ingest_id.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|row| row.requested_at_unix_nanos)
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|row| row.applied_at_unix_nanos)
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.payload_json.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.error_message.as_deref())
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn wal_documents_batch(rows: &[crate::build_state::WalDocumentState]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("wal_id", DataType::Utf8, false),
        Field::new("document_path", DataType::Utf8, false),
        Field::new("document_kind", DataType::Utf8, false),
        Field::new("change_kind", DataType::Utf8, false),
        Field::new("content_hash_before", DataType::Utf8, true),
        Field::new("content_hash_after", DataType::Utf8, true),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.wal_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.document_path.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.document_kind.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.change_kind.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.content_hash_before.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.content_hash_after.as_deref())
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn wal_effects_batch(rows: &[crate::build_state::WalEffectState]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("wal_id", DataType::Utf8, false),
        Field::new("effect_kind", DataType::Utf8, false),
        Field::new("effect_payload_json", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.wal_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.effect_kind.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.effect_payload_json.as_str()))
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

#[cfg(test)]
mod tests {
    use super::{IngestAppendRequest, ingest_turn};
    use crate::{TemboConfig, build_query_engine};
    use std::fs;
    use tempfile::tempdir;

    #[tokio::test]
    async fn ingest_turn_records_event_returns_context_and_materializes_message() {
        let temp = tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("wiki")).expect("wiki dir");
        fs::write(
            temp.path().join("wiki/lsm-tree.md"),
            "---\ntitle: LSM Tree\ndoc_type: concept\nknowledge_type: wiki\nsummary: Storage engine note.\nentities:\n  - LSM-Tree\n---\nLSM trees power storage engines.\n",
        )
        .expect("write wiki");
        let config = TemboConfig::default();
        let result = ingest_turn(
            temp.path(),
            &config,
            &IngestAppendRequest {
                session_id: "demo".to_string(),
                speaker: "alice".to_string(),
                role: "user".to_string(),
                text: "How does LSM-Tree relate to board dinner?".to_string(),
                title: None,
                timestamp: Some("2026-04-11T10:00:00Z".to_string()),
                component_type: Some("question".to_string()),
                entities: vec!["LSM-Tree".to_string()],
                event: Some("board dinner".to_string()),
            },
        )
        .await
        .expect("ingest");

        assert!(
            result
                .retrieval
                .documents_pretty
                .contains("wiki/lsm-tree.md")
        );
        assert!(temp.path().join("sessions/demo/messages/001.md").is_file());
        let engine = build_query_engine(temp.path(), &config)
            .await
            .expect("engine");
        let events = engine
            .query("SELECT ingest_id, status, materialized_message_path FROM ingest_events")
            .await
            .expect("ingest events");
        assert!(events.pretty.contains("materialized"));
        assert!(events.pretty.contains("sessions/demo/messages/001.md"));
    }
}
