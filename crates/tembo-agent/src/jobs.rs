use std::collections::BTreeSet;
use std::path::Path;
use tembo_core::{
    AgentProposalConflictDraft, AgentProposalDraft, QueryEngine, Result, TemboConfig,
    build_query_engine, submit_agent_proposal,
};

use crate::provider::{ProviderFactory, ProviderRequest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionRun {
    pub reviewed_candidates: usize,
    pub created_proposals: usize,
    pub skipped_candidates: usize,
    pub proposal_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReviewCandidate {
    operation_id: String,
    source_document_path: String,
    candidate_document_id: String,
    candidate_path: String,
    shared_entities_json: String,
    shared_events_json: String,
}

pub async fn run_session_to_wiki_compaction(
    root: &Path,
    config: &TemboConfig,
) -> Result<CompactionRun> {
    let engine = build_query_engine(root, config).await?;
    let provider = ProviderFactory::from_config(config)?;
    let candidates = load_review_candidates(&engine).await?;
    let mut proposal_ids = Vec::new();
    let mut skipped = 0;

    for candidate in &candidates {
        let detail = load_candidate_detail(&engine, candidate).await?;
        let Some(detail) = detail else {
            skipped += 1;
            continue;
        };
        let provider_response = provider
            .synthesize(&ProviderRequest {
                source_document_path: candidate.source_document_path.clone(),
                target_path: candidate.candidate_path.clone(),
                source_title: detail.source_title.clone(),
                source_summary: detail.source_summary.clone(),
                target_title: detail.target_title.clone(),
                target_summary: detail.target_summary.clone(),
                message_text: detail.message_text.clone(),
                shared_entities: parse_json_list(&candidate.shared_entities_json),
                shared_events: parse_json_list(&candidate.shared_events_json),
            })
            .await?;
        let proposal = submit_agent_proposal(
            root,
            &AgentProposalDraft {
                operation_kind: "session_to_wiki_compaction".to_string(),
                proposal_kind: "agent_session_to_wiki_compaction".to_string(),
                source_document_path: candidate.source_document_path.clone(),
                target_path: Some(candidate.candidate_path.clone()),
                summary: provider_response.summary,
                conflicts: vec![AgentProposalConflictDraft {
                    candidate_document_id: candidate.candidate_document_id.clone(),
                    candidate_path: candidate.candidate_path.clone(),
                    conflict_kind: "compaction_candidate".to_string(),
                    shared_entities_json: candidate.shared_entities_json.clone(),
                    shared_events_json: candidate.shared_events_json.clone(),
                }],
            },
        )?;
        proposal_ids.push(proposal.proposal_id);
    }

    Ok(CompactionRun {
        reviewed_candidates: candidates.len(),
        created_proposals: proposal_ids.len(),
        skipped_candidates: skipped,
        proposal_ids,
    })
}

async fn load_review_candidates(engine: &QueryEngine) -> Result<Vec<ReviewCandidate>> {
    let result = engine
        .query(
            "SELECT q.operation_id, q.source_document_path, q.candidate_document_id, q.candidate_path, \
                    q.shared_entities_json, q.shared_events_json \
             FROM knowledge_review_queue q \
             JOIN wal_operations w ON w.operation_id = q.operation_id \
             WHERE q.proposal_kind = 'session_memory_review' \
               AND q.status = 'review_required' \
               AND q.candidate_path IS NOT NULL \
               AND w.status = 'applied' \
               AND NOT EXISTS ( \
                 SELECT 1 \
                 FROM knowledge_proposals existing \
                 WHERE existing.proposal_kind = 'agent_session_to_wiki_compaction' \
                   AND existing.source_document_path = q.source_document_path \
                   AND COALESCE(existing.target_path, '') = COALESCE(q.candidate_path, '') \
               ) \
             ORDER BY q.created_at_unix_nanos, q.candidate_path",
        )
        .await?;

    let mut rows = Vec::new();
    for batch in result.batches {
        for row in 0..batch.num_rows() {
            rows.push(ReviewCandidate {
                operation_id: string_value(&batch, 0, row)?,
                source_document_path: string_value(&batch, 1, row)?,
                candidate_document_id: string_value(&batch, 2, row)?,
                candidate_path: string_value(&batch, 3, row)?,
                shared_entities_json: string_value(&batch, 4, row)?,
                shared_events_json: string_value(&batch, 5, row)?,
            });
        }
    }
    Ok(rows)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CandidateDetail {
    source_title: String,
    source_summary: String,
    target_title: String,
    target_summary: String,
    message_text: String,
}

async fn load_candidate_detail(
    engine: &QueryEngine,
    candidate: &ReviewCandidate,
) -> Result<Option<CandidateDetail>> {
    let sql = format!(
        "SELECT \
            src.title AS source_title, \
            src.summary AS source_summary, \
            tgt.title AS target_title, \
            tgt.summary AS target_summary, \
            COALESCE(msg.text, '') AS message_text \
         FROM documents src \
         JOIN documents tgt ON tgt.path = '{}' \
         LEFT JOIN messages msg ON msg.source_path = src.path \
         WHERE src.path = '{}'",
        escape_sql_string(&candidate.candidate_path),
        escape_sql_string(&candidate.source_document_path)
    );
    let result = engine.query(&sql).await?;
    let Some(batch) = result.batches.first() else {
        return Ok(None);
    };
    if batch.num_rows() == 0 {
        return Ok(None);
    }
    Ok(Some(CandidateDetail {
        source_title: string_value(batch, 0, 0)?,
        source_summary: string_value(batch, 1, 0)?,
        target_title: string_value(batch, 2, 0)?,
        target_summary: string_value(batch, 3, 0)?,
        message_text: string_value(batch, 4, 0)?,
    }))
}

fn parse_json_list(value: &str) -> Vec<String> {
    let mut items = BTreeSet::new();
    if let Ok(serde_json::Value::Array(values)) = serde_json::from_str::<serde_json::Value>(value) {
        for value in values {
            if let Some(text) = value.as_str() {
                let normalized = text.trim();
                if !normalized.is_empty() {
                    items.insert(normalized.to_string());
                }
            }
        }
    }
    items.into_iter().collect()
}

fn escape_sql_string(value: &str) -> String {
    value.replace('\'', "''")
}

fn string_value(
    batch: &datafusion::arrow::record_batch::RecordBatch,
    index: usize,
    row: usize,
) -> Result<String> {
    let column = batch.column(index);
    if let Some(array) = column
        .as_any()
        .downcast_ref::<datafusion::arrow::array::StringArray>()
    {
        return Ok(array.value(row).to_string());
    }
    if let Some(array) = column
        .as_any()
        .downcast_ref::<datafusion::arrow::array::LargeStringArray>()
    {
        return Ok(array.value(row).to_string());
    }
    if let Some(array) = column
        .as_any()
        .downcast_ref::<datafusion::arrow::array::StringViewArray>()
    {
        return Ok(array.value(row).to_string());
    }
    Err(tembo_core::TemboError::InvalidVaultOperation(format!(
        "expected string column at index {index}"
    )))
}

#[cfg(test)]
mod tests {
    use super::run_session_to_wiki_compaction;
    use std::fs;
    use tembo_core::{
        AppendSessionMessageRequest, TemboConfig, append_session_message, build_query_engine,
    };
    use tempfile::tempdir;

    #[tokio::test]
    async fn session_to_wiki_compaction_creates_agent_draft_proposal() {
        let temp = tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("wiki")).expect("wiki dir");
        fs::write(
            temp.path().join("wiki/lsm-tree.md"),
            "---\ntitle: LSM Tree\ndoc_type: concept\nknowledge_type: wiki\nsummary: Existing wiki note.\nentities:\n  - LSM-Tree\nevents:\n  - board dinner\n---\nExisting note.\n",
        )
        .expect("write wiki note");

        let config = TemboConfig::default();
        append_session_message(
            temp.path(),
            &config,
            &AppendSessionMessageRequest {
                session_id: "demo".to_string(),
                speaker: "alice".to_string(),
                role: "user".to_string(),
                text: "LSM-Tree came up again after the board dinner.".to_string(),
                title: Some("Demo Session".to_string()),
                timestamp: Some("2026-04-11T10:00:00Z".to_string()),
                component_type: Some("fact".to_string()),
                entities: vec!["LSM-Tree".to_string()],
                event: Some("board dinner".to_string()),
            },
        )
        .await
        .expect("append session");

        let run = run_session_to_wiki_compaction(temp.path(), &config)
            .await
            .expect("run compaction");
        assert_eq!(run.created_proposals, 1);

        let engine = build_query_engine(temp.path(), &config)
            .await
            .expect("build engine");
        let result = engine
            .query(
                "SELECT proposal_kind, status, target_path \
                 FROM knowledge_proposals \
                 WHERE proposal_kind = 'agent_session_to_wiki_compaction'",
            )
            .await
            .expect("query proposals");
        assert!(result.pretty.contains("agent_session_to_wiki_compaction"));
        assert!(result.pretty.contains("draft"));
        assert!(result.pretty.contains("wiki/lsm-tree.md"));

        let wal = engine
            .query(
                "SELECT source, operation_kind \
                 FROM wal_operations \
                 WHERE source = 'agent'",
            )
            .await
            .expect("query wal");
        assert!(wal.pretty.contains("session_to_wiki_compaction"));
    }
}
