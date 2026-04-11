use crate::build_state::{
    KnowledgeProposalState, ProposalConflictState, UpdateDocumentState, begin_update_operation,
    begin_wal_operation, complete_update_operation, complete_wal_operation, fail_update_operation,
    load_knowledge_proposals, save_knowledge_proposal,
};
use crate::config::TemboConfig;
use crate::error::{Result, TemboError};
use crate::query::QueryEngine;
use crate::table_provider::TemboTableProvider;
use datafusion::arrow::array::{
    ArrayRef, Int64Array, LargeStringArray, StringArray, StringViewArray,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::prelude::SessionContext;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOperationKind {
    AppendSessionMessage,
}

impl UpdateOperationKind {
    fn as_str(&self) -> &'static str {
        match self {
            Self::AppendSessionMessage => "append_session_message",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentWrite {
    pub path: PathBuf,
    pub document_kind: String,
    pub change_kind: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateResult {
    pub operation_id: String,
    pub operation_kind: UpdateOperationKind,
    pub written_paths: Vec<PathBuf>,
    pub mirror_invalidated: bool,
    pub proposal_id: Option<String>,
    pub proposal_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppendSessionMessageRequest {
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

#[derive(Debug, Clone, Serialize)]
struct AppendSessionMessageMetadata<'a> {
    session_id: &'a str,
    speaker: &'a str,
    role: &'a str,
    title: Option<&'a str>,
    timestamp: Option<&'a str>,
    component_type: Option<&'a str>,
    entities: &'a [String],
    event: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeProposal {
    pub proposal_id: String,
    pub operation_id: String,
    pub proposal_kind: String,
    pub status: String,
    pub source_document_path: String,
    pub target_path: Option<String>,
    pub summary: String,
    pub created_at_unix_nanos: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalConflict {
    pub proposal_id: String,
    pub candidate_document_id: String,
    pub candidate_path: String,
    pub conflict_kind: String,
    pub shared_entities_json: String,
    pub shared_events_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentProposalDraft {
    pub operation_kind: String,
    pub proposal_kind: String,
    pub source_document_path: String,
    pub target_path: Option<String>,
    pub summary: String,
    pub conflicts: Vec<AgentProposalConflictDraft>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentProposalConflictDraft {
    pub candidate_document_id: String,
    pub candidate_path: String,
    pub conflict_kind: String,
    pub shared_entities_json: String,
    pub shared_events_json: String,
}

pub async fn append_session_message(
    root: &Path,
    config: &TemboConfig,
    request: &AppendSessionMessageRequest,
) -> Result<UpdateResult> {
    let metadata = serde_json::to_string(&AppendSessionMessageMetadata {
        session_id: &request.session_id,
        speaker: &request.speaker,
        role: &request.role,
        title: request.title.as_deref(),
        timestamp: request.timestamp.as_deref(),
        component_type: request.component_type.as_deref(),
        entities: &request.entities,
        event: request.event.as_deref(),
    })
    .map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "failed to serialize append-session metadata: {error}"
        ))
    })?;
    let operation_kind = UpdateOperationKind::AppendSessionMessage;
    let operation_id = begin_update_operation(root, operation_kind.as_str(), &metadata)?;

    match apply_append_session_message(root, config, request) {
        Ok(writes) => {
            let document_rows = writes
                .iter()
                .map(|write| UpdateDocumentState {
                    document_path: write.path.to_string_lossy().replace('\\', "/"),
                    document_kind: write.document_kind.clone(),
                    change_kind: write.change_kind.clone(),
                    content_hash: write.content_hash.clone(),
                })
                .collect::<Vec<_>>();
            if let Err(error) = complete_update_operation(root, &operation_id, &document_rows) {
                let _ = fail_update_operation(root, &operation_id, &error.to_string());
                return Err(error);
            }
            let primary_source_path = writes
                .last()
                .map(|write| write.path.strip_prefix(root).unwrap_or(&write.path))
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .ok_or_else(|| {
                    TemboError::InvalidVaultOperation(
                        "append session message did not write any document".to_string(),
                    )
                })?;
            let (proposal, _conflicts) = detect_and_record_proposal(
                root,
                config,
                &operation_id,
                &primary_source_path,
                request,
            )
            .await?;
            Ok(UpdateResult {
                operation_id,
                operation_kind,
                written_paths: writes.into_iter().map(|write| write.path).collect(),
                mirror_invalidated: true,
                proposal_id: Some(proposal.proposal_id),
                proposal_status: Some(proposal.status),
            })
        }
        Err(error) => {
            let _ = fail_update_operation(root, &operation_id, &error.to_string());
            Err(error)
        }
    }
}

pub(crate) async fn register_proposal_tables(context: &SessionContext, root: &Path) -> Result<()> {
    let (proposals, conflicts) = load_proposals(root)?;
    let proposals_batch = knowledge_proposals_batch(&proposals)?;
    let conflicts_batch = proposal_conflicts_batch(&conflicts)?;
    let proposals_provider =
        TemboTableProvider::new(proposals_batch.schema(), vec![vec![proposals_batch]])?;
    let conflicts_provider =
        TemboTableProvider::new(conflicts_batch.schema(), vec![vec![conflicts_batch]])?;
    context.register_table("knowledge_proposals", Arc::new(proposals_provider))?;
    context.register_table("proposal_conflicts", Arc::new(conflicts_provider))?;
    Ok(())
}

pub fn submit_agent_proposal(root: &Path, draft: &AgentProposalDraft) -> Result<KnowledgeProposal> {
    let payload_json = serde_json::to_string(draft).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "failed to serialize agent proposal draft: {error}"
        ))
    })?;
    let operation_id =
        begin_wal_operation(root, &draft.operation_kind, "agent", None, &payload_json)?;
    let proposal = KnowledgeProposal {
        proposal_id: format!("proposal-{operation_id}"),
        operation_id: operation_id.clone(),
        proposal_kind: draft.proposal_kind.clone(),
        status: "draft".to_string(),
        source_document_path: draft.source_document_path.clone(),
        target_path: draft.target_path.clone(),
        summary: draft.summary.clone(),
        created_at_unix_nanos: chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
    };
    let conflicts = draft
        .conflicts
        .iter()
        .map(|conflict| ProposalConflictState {
            proposal_id: proposal.proposal_id.clone(),
            candidate_document_id: conflict.candidate_document_id.clone(),
            candidate_path: conflict.candidate_path.clone(),
            conflict_kind: conflict.conflict_kind.clone(),
            shared_entities_json: conflict.shared_entities_json.clone(),
            shared_events_json: conflict.shared_events_json.clone(),
        })
        .collect::<Vec<_>>();

    if let Err(error) = save_knowledge_proposal(
        root,
        &KnowledgeProposalState {
            proposal_id: proposal.proposal_id.clone(),
            operation_id: proposal.operation_id.clone(),
            proposal_kind: proposal.proposal_kind.clone(),
            status: proposal.status.clone(),
            source_document_path: proposal.source_document_path.clone(),
            target_path: proposal.target_path.clone(),
            summary: proposal.summary.clone(),
            created_at_unix_nanos: proposal.created_at_unix_nanos,
        },
        &conflicts,
    ) {
        let _ = fail_update_operation(root, &operation_id, &error.to_string());
        return Err(error);
    }

    if let Err(error) = complete_wal_operation(root, &operation_id, &[], &[], false) {
        let _ = fail_update_operation(root, &operation_id, &error.to_string());
        return Err(error);
    }

    Ok(proposal)
}

fn load_proposals(root: &Path) -> Result<(Vec<KnowledgeProposal>, Vec<ProposalConflict>)> {
    let (proposals, conflicts) = load_knowledge_proposals(root)?;
    Ok((
        proposals
            .into_iter()
            .map(|proposal| KnowledgeProposal {
                proposal_id: proposal.proposal_id,
                operation_id: proposal.operation_id,
                proposal_kind: proposal.proposal_kind,
                status: proposal.status,
                source_document_path: proposal.source_document_path,
                target_path: proposal.target_path,
                summary: proposal.summary,
                created_at_unix_nanos: proposal.created_at_unix_nanos,
            })
            .collect(),
        conflicts
            .into_iter()
            .map(|conflict| ProposalConflict {
                proposal_id: conflict.proposal_id,
                candidate_document_id: conflict.candidate_document_id,
                candidate_path: conflict.candidate_path,
                conflict_kind: conflict.conflict_kind,
                shared_entities_json: conflict.shared_entities_json,
                shared_events_json: conflict.shared_events_json,
            })
            .collect(),
    ))
}

async fn detect_and_record_proposal(
    root: &Path,
    config: &TemboConfig,
    operation_id: &str,
    source_document_path: &str,
    request: &AppendSessionMessageRequest,
) -> Result<(KnowledgeProposal, Vec<ProposalConflict>)> {
    let index = crate::build_index(root, config)?;
    let engine = QueryEngine::try_from_index(root, index, &[]).await?;
    let entity_sql = format!(
        "SELECT d.document_id, d.path, de.entity_name \
         FROM documents d \
         JOIN document_entities de ON d.document_id = de.document_id \
         WHERE d.path <> '{}' \
           AND d.knowledge_type <> 'memory' \
           AND de.entity_id IN ( \
             SELECT entity_id \
             FROM documents src \
             JOIN document_entities sde ON src.document_id = sde.document_id \
             WHERE src.path = '{}' \
           ) \
         ORDER BY d.path, de.entity_name",
        escape_sql_string(source_document_path),
        escape_sql_string(source_document_path)
    );
    let event_sql = format!(
        "SELECT d.document_id, d.path, ev.event_name \
         FROM documents d \
         JOIN document_events ev ON d.document_id = ev.document_id \
         WHERE d.path <> '{}' \
           AND d.knowledge_type <> 'memory' \
           AND ev.event_id IN ( \
             SELECT event_id \
             FROM documents src \
             JOIN document_events sev ON src.document_id = sev.document_id \
             WHERE src.path = '{}' \
           ) \
         ORDER BY d.path, ev.event_name",
        escape_sql_string(source_document_path),
        escape_sql_string(source_document_path)
    );

    let entity_rows = engine.query(&entity_sql).await?.batches;
    let event_rows = engine.query(&event_sql).await?.batches;

    let mut by_candidate: BTreeMap<(String, String), (Vec<String>, Vec<String>)> = BTreeMap::new();
    for batch in entity_rows {
        for row in 0..batch.num_rows() {
            let key = (string_value(&batch, 0, row)?, string_value(&batch, 1, row)?);
            by_candidate
                .entry(key)
                .or_default()
                .0
                .push(string_value(&batch, 2, row)?);
        }
    }
    for batch in event_rows {
        for row in 0..batch.num_rows() {
            let key = (string_value(&batch, 0, row)?, string_value(&batch, 1, row)?);
            by_candidate
                .entry(key)
                .or_default()
                .1
                .push(string_value(&batch, 2, row)?);
        }
    }

    let proposal_id = format!("proposal-{operation_id}");
    let conflicts = by_candidate
        .into_iter()
        .map(
            |(
                (candidate_document_id, candidate_path),
                (mut shared_entities, mut shared_events),
            )| {
                shared_entities.sort();
                shared_entities.dedup();
                shared_events.sort();
                shared_events.dedup();
                let conflict_kind = if !shared_entities.is_empty() && !shared_events.is_empty() {
                    "semantic_overlap"
                } else if !shared_entities.is_empty() {
                    "entity_overlap"
                } else {
                    "event_overlap"
                };
                ProposalConflict {
                    proposal_id: proposal_id.clone(),
                    candidate_document_id,
                    candidate_path,
                    conflict_kind: conflict_kind.to_string(),
                    shared_entities_json: serde_json::to_string(&shared_entities)
                        .unwrap_or_else(|_| "[]".to_string()),
                    shared_events_json: serde_json::to_string(&shared_events)
                        .unwrap_or_else(|_| "[]".to_string()),
                }
            },
        )
        .collect::<Vec<_>>();
    let status = if conflicts.is_empty() {
        "recorded"
    } else {
        "review_required"
    };
    let proposal = KnowledgeProposal {
        proposal_id: proposal_id.clone(),
        operation_id: operation_id.to_string(),
        proposal_kind: "session_memory_review".to_string(),
        status: status.to_string(),
        source_document_path: source_document_path.to_string(),
        target_path: None,
        summary: summarize_request(request),
        created_at_unix_nanos: chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
    };

    save_knowledge_proposal(
        root,
        &KnowledgeProposalState {
            proposal_id: proposal.proposal_id.clone(),
            operation_id: proposal.operation_id.clone(),
            proposal_kind: proposal.proposal_kind.clone(),
            status: proposal.status.clone(),
            source_document_path: proposal.source_document_path.clone(),
            target_path: proposal.target_path.clone(),
            summary: proposal.summary.clone(),
            created_at_unix_nanos: proposal.created_at_unix_nanos,
        },
        &conflicts
            .iter()
            .map(|conflict| ProposalConflictState {
                proposal_id: conflict.proposal_id.clone(),
                candidate_document_id: conflict.candidate_document_id.clone(),
                candidate_path: conflict.candidate_path.clone(),
                conflict_kind: conflict.conflict_kind.clone(),
                shared_entities_json: conflict.shared_entities_json.clone(),
                shared_events_json: conflict.shared_events_json.clone(),
            })
            .collect::<Vec<_>>(),
    )?;
    Ok((proposal, conflicts))
}

fn apply_append_session_message(
    root: &Path,
    config: &TemboConfig,
    request: &AppendSessionMessageRequest,
) -> Result<Vec<DocumentWrite>> {
    let session_dir = root.join("sessions").join(&request.session_id);
    let messages_dir = session_dir.join("messages");
    fs::create_dir_all(&messages_dir)?;
    let session_doc_type = "session";
    let message_doc_type = "session_message";
    let session_knowledge_type = config
        .knowledge
        .knowledge_type_for_doc_type(session_doc_type)
        .unwrap_or(config.knowledge.default_knowledge_type.as_str());
    let message_knowledge_type = config
        .knowledge
        .knowledge_type_for_doc_type(message_doc_type)
        .unwrap_or(config.knowledge.default_knowledge_type.as_str());

    let mut writes = Vec::new();
    let session_index = session_dir.join("index.md");
    if !session_index.exists() {
        let content = format!(
            "---\ntitle: {}\ndoc_type: {session_doc_type}\nknowledge_type: {session_knowledge_type}\nsession_id: {}\nsession_index: 1\nstarted_at: {}\n---\nSession history for {}.\n",
            request.title.as_deref().unwrap_or(&request.session_id),
            request.session_id,
            request.timestamp.as_deref().unwrap_or(""),
            request.session_id
        );
        fs::write(&session_index, &content)?;
        writes.push(DocumentWrite {
            path: session_index,
            document_kind: "session".to_string(),
            change_kind: "create".to_string(),
            content_hash: blake3::hash(content.as_bytes()).to_hex().to_string(),
        });
    }

    let next_index = next_message_index(&messages_dir)?;
    let file_name = format!("{next_index:03}.md");
    let path = messages_dir.join(file_name);
    let message_title = request.title.as_deref().unwrap_or("Message");
    let entities_yaml = if request.entities.is_empty() {
        String::new()
    } else {
        format!(
            "entities:\n{}",
            request
                .entities
                .iter()
                .map(|entity| format!("  - {entity}\n"))
                .collect::<String>()
        )
    };
    let event_yaml = request
        .event
        .as_deref()
        .map(|value| format!("events:\n  - {value}\n"))
        .unwrap_or_default();
    let timestamp_yaml = request
        .timestamp
        .as_deref()
        .map(|value| format!("timestamp: {value}\n"))
        .unwrap_or_default();
    let component_yaml = request
        .component_type
        .as_deref()
        .map(|value| format!("component_type: {value}\n"))
        .unwrap_or_default();
    let content = format!(
        "---\ntitle: {message_title}\ndoc_type: {message_doc_type}\nknowledge_type: {message_knowledge_type}\nsession_id: {}\nmessage_id: {next_index:03}\nturn_index: {next_index}\nspeaker: {}\nrole: {}\n{timestamp_yaml}{component_yaml}{event_yaml}{entities_yaml}---\n{}\n",
        request.session_id, request.speaker, request.role, request.text,
    );
    fs::write(&path, &content)?;
    writes.push(DocumentWrite {
        path,
        document_kind: "session_message".to_string(),
        change_kind: "create".to_string(),
        content_hash: blake3::hash(content.as_bytes()).to_hex().to_string(),
    });

    Ok(writes)
}

fn next_message_index(messages_dir: &Path) -> Result<i32> {
    let mut max_index = 0;
    for entry in fs::read_dir(messages_dir)? {
        let entry = entry?;
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        if let Ok(index) = stem.parse::<i32>() {
            max_index = max_index.max(index);
        }
    }
    Ok(max_index + 1)
}

fn summarize_request(request: &AppendSessionMessageRequest) -> String {
    let text = request.text.trim();
    if text.len() <= 160 {
        text.to_string()
    } else {
        format!("{}...", &text[..157])
    }
}

fn escape_sql_string(value: &str) -> String {
    value.replace('\'', "''")
}

fn knowledge_proposals_batch(rows: &[KnowledgeProposal]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("proposal_id", DataType::Utf8, false),
        Field::new("operation_id", DataType::Utf8, false),
        Field::new("proposal_kind", DataType::Utf8, false),
        Field::new("status", DataType::Utf8, false),
        Field::new("source_document_path", DataType::Utf8, false),
        Field::new("target_path", DataType::Utf8, true),
        Field::new("summary", DataType::Utf8, false),
        Field::new("created_at_unix_nanos", DataType::Int64, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.proposal_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.operation_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.proposal_kind.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.status.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.source_document_path.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.target_path.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.summary.as_str()))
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

fn proposal_conflicts_batch(rows: &[ProposalConflict]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("proposal_id", DataType::Utf8, false),
        Field::new("candidate_document_id", DataType::Utf8, false),
        Field::new("candidate_path", DataType::Utf8, false),
        Field::new("conflict_kind", DataType::Utf8, false),
        Field::new("shared_entities_json", DataType::Utf8, false),
        Field::new("shared_events_json", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.proposal_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.candidate_document_id.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.candidate_path.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.conflict_kind.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.shared_entities_json.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.shared_events_json.as_str()))
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn string_value(batch: &RecordBatch, index: usize, row: usize) -> Result<String> {
    let column = batch.column(index);
    if let Some(array) = column.as_any().downcast_ref::<StringArray>() {
        return Ok(array.value(row).to_string());
    }
    if let Some(array) = column.as_any().downcast_ref::<LargeStringArray>() {
        return Ok(array.value(row).to_string());
    }
    if let Some(array) = column.as_any().downcast_ref::<StringViewArray>() {
        return Ok(array.value(row).to_string());
    }
    Err(TemboError::InvalidVaultOperation(format!(
        "expected string column at index {index} in proposal query batch"
    )))
}

#[cfg(test)]
mod tests {
    use super::{
        AgentProposalConflictDraft, AgentProposalDraft, AppendSessionMessageRequest,
        append_session_message, submit_agent_proposal,
    };
    use crate::{TemboConfig, build_query_engine};
    use rusqlite::Connection;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn append_session_message_writes_files_and_operation_log() {
        let temp = tempdir().expect("tempdir");
        let request = AppendSessionMessageRequest {
            session_id: "demo".to_string(),
            speaker: "alice".to_string(),
            role: "user".to_string(),
            text: "hello world".to_string(),
            title: Some("Demo Session".to_string()),
            timestamp: Some("2026-04-11T10:00:00Z".to_string()),
            component_type: Some("fact".to_string()),
            entities: vec!["Alice".to_string()],
            event: Some("board dinner".to_string()),
        };

        let result = tokio::runtime::Runtime::new()
            .expect("runtime")
            .block_on(append_session_message(
                temp.path(),
                &TemboConfig::default(),
                &request,
            ))
            .expect("append");

        assert_eq!(
            result.operation_kind,
            super::UpdateOperationKind::AppendSessionMessage
        );
        assert_eq!(result.written_paths.len(), 2);
        assert!(temp.path().join("sessions/demo/index.md").is_file());
        assert!(temp.path().join("sessions/demo/messages/001.md").is_file());

        let connection =
            Connection::open(temp.path().join(".tembo/state/state.db")).expect("open sqlite");
        let status: String = connection
            .query_row(
                "SELECT status FROM wal_operations WHERE operation_id = ?1",
                [result.operation_id.as_str()],
                |row| row.get(0),
            )
            .expect("operation status");
        assert_eq!(status, "applied");
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM wal_documents WHERE wal_id = ?1",
                [format!("wal-{}", result.operation_id)],
                |row| row.get(0),
            )
            .expect("document count");
        assert_eq!(count, 2);
    }

    #[tokio::test]
    async fn append_session_message_invalidates_existing_mirror() {
        let temp = tempdir().expect("tempdir");
        fs::write(temp.path().join("index.md"), "# Home").expect("write note");
        let config = TemboConfig::default();
        let _engine = build_query_engine(temp.path(), &config)
            .await
            .expect("build query engine");
        assert!(temp.path().join(".tembo/mirror/documents").is_dir());

        let request = AppendSessionMessageRequest {
            session_id: "demo".to_string(),
            speaker: "alice".to_string(),
            role: "user".to_string(),
            text: "hello world".to_string(),
            title: Some("Demo Session".to_string()),
            timestamp: Some("2026-04-11T10:00:00Z".to_string()),
            component_type: Some("fact".to_string()),
            entities: vec!["Alice".to_string()],
            event: Some("board dinner".to_string()),
        };
        let result = append_session_message(temp.path(), &config, &request)
            .await
            .expect("append");
        assert_eq!(result.proposal_status.as_deref(), Some("recorded"));

        let connection =
            Connection::open(temp.path().join(".tembo/state/state.db")).expect("open sqlite");
        let proposal_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM knowledge_proposals", [], |row| {
                row.get(0)
            })
            .expect("proposal rows");
        assert_eq!(proposal_rows, 1);

        let rebuilt = build_query_engine(temp.path(), &config)
            .await
            .expect("rebuild query engine");
        let result = rebuilt
            .query("SELECT path FROM documents WHERE path LIKE 'sessions/%' ORDER BY path")
            .await
            .expect("query documents");
        assert!(result.pretty.contains("sessions/demo/index.md"));
        assert!(result.pretty.contains("sessions/demo/messages/001.md"));
    }

    #[tokio::test]
    async fn append_session_message_creates_review_required_proposal_when_overlap_exists() {
        let temp = tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("wiki")).expect("wiki dir");
        fs::write(
            temp.path().join("wiki/lsm-tree.md"),
            "---\ntitle: LSM Tree\ndoc_type: concept\nknowledge_type: wiki\nentities:\n  - Alice\nevents:\n  - board dinner\n---\nExisting note.\n",
        )
        .expect("write wiki note");
        let config = TemboConfig::default();

        let request = AppendSessionMessageRequest {
            session_id: "demo".to_string(),
            speaker: "alice".to_string(),
            role: "user".to_string(),
            text: "Alice mentioned LSM-Tree after the board dinner.".to_string(),
            title: Some("Demo Session".to_string()),
            timestamp: Some("2026-04-11T10:00:00Z".to_string()),
            component_type: Some("fact".to_string()),
            entities: vec!["Alice".to_string()],
            event: Some("board dinner".to_string()),
        };
        let result = append_session_message(temp.path(), &config, &request)
            .await
            .expect("append");
        assert_eq!(result.proposal_status.as_deref(), Some("review_required"));

        let engine = build_query_engine(temp.path(), &config)
            .await
            .expect("build engine");
        let queue = engine
            .query(
                "SELECT proposal_id, status, candidate_path, conflict_kind \
                 FROM knowledge_review_queue ORDER BY candidate_path",
            )
            .await
            .expect("review queue");
        assert!(queue.pretty.contains("review_required"));
        assert!(queue.pretty.contains("wiki/lsm-tree.md"));
        assert!(queue.pretty.contains("semantic_overlap"));
    }

    #[test]
    fn submit_agent_proposal_records_agent_wal_operation() {
        let temp = tempdir().expect("tempdir");
        let proposal = submit_agent_proposal(
            temp.path(),
            &AgentProposalDraft {
                operation_kind: "session_to_wiki_compaction".to_string(),
                proposal_kind: "agent_session_to_wiki_compaction".to_string(),
                source_document_path: "sessions/demo/messages/001.md".to_string(),
                target_path: Some("wiki/lsm-tree.md".to_string()),
                summary: "Draft a wiki refinement from session evidence.".to_string(),
                conflicts: vec![AgentProposalConflictDraft {
                    candidate_document_id: "doc-1".to_string(),
                    candidate_path: "wiki/lsm-tree.md".to_string(),
                    conflict_kind: "compaction_candidate".to_string(),
                    shared_entities_json: "[\"LSM-Tree\"]".to_string(),
                    shared_events_json: "[\"board dinner\"]".to_string(),
                }],
            },
        )
        .expect("submit");

        assert_eq!(proposal.proposal_kind, "agent_session_to_wiki_compaction");
        let connection =
            Connection::open(temp.path().join(".tembo/state/state.db")).expect("open sqlite");
        let source: String = connection
            .query_row(
                "SELECT source FROM wal_operations WHERE operation_id = ?1",
                [proposal.operation_id.as_str()],
                |row| row.get(0),
            )
            .expect("wal source");
        assert_eq!(source, "agent");
    }
}
