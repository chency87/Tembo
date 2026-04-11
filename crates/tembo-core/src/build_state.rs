use crate::diagnostics::{BuildDiagnostic, DiagnosticKind, DiagnosticSeverity};
use crate::domain::{AssetRow, EntityType, ParsedFile};
use crate::error::{Result, TemboError};
use chrono::Utc;
use datafusion::arrow::array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use rusqlite::{Connection, Transaction, params};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const STATE_DIR: &str = ".tembo/state";
const STATE_DB_FILE: &str = "state.db";

#[derive(Debug, Clone, Default)]
pub(crate) struct BuildState {
    pub(crate) sources: BTreeMap<String, SourceStateEntry>,
    pub(crate) rendered_pages: BTreeMap<String, RenderedPageState>,
    pub(crate) copied_assets: BTreeMap<String, CopiedAssetState>,
    pub(crate) knowledge_mirror: Option<KnowledgeMirrorState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KnowledgeMirrorState {
    pub(crate) fingerprint: String,
    pub(crate) generated_at_unix_nanos: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceStateEntry {
    pub(crate) file_size_bytes: u64,
    pub(crate) modified_unix_nanos: Option<u64>,
    pub(crate) content_hash: String,
    pub(crate) parsed: ParsedFile,
    pub(crate) diagnostics: Vec<BuildDiagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderedPageState {
    pub(crate) output_path: String,
    pub(crate) source_content_hash: String,
    pub(crate) render_fingerprint: String,
    pub(crate) backlink_sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopiedAssetState {
    pub(crate) output_path: String,
    pub(crate) source_content_hash: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ScanStateDelta {
    pub(crate) added: usize,
    pub(crate) changed: usize,
    pub(crate) unchanged: usize,
    pub(crate) deleted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdateDocumentState {
    pub(crate) document_path: String,
    pub(crate) document_kind: String,
    pub(crate) change_kind: String,
    pub(crate) content_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KnowledgeProposalState {
    pub(crate) proposal_id: String,
    pub(crate) operation_id: String,
    pub(crate) proposal_kind: String,
    pub(crate) status: String,
    pub(crate) source_document_path: String,
    pub(crate) target_path: Option<String>,
    pub(crate) summary: String,
    pub(crate) created_at_unix_nanos: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProposalConflictState {
    pub(crate) proposal_id: String,
    pub(crate) candidate_document_id: String,
    pub(crate) candidate_path: String,
    pub(crate) conflict_kind: String,
    pub(crate) shared_entities_json: String,
    pub(crate) shared_events_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IngestEventState {
    pub(crate) ingest_id: String,
    pub(crate) session_id: String,
    pub(crate) turn_id: String,
    pub(crate) source: String,
    pub(crate) speaker: String,
    pub(crate) role: String,
    pub(crate) timestamp: Option<String>,
    pub(crate) raw_text: String,
    pub(crate) attachments_json: String,
    pub(crate) status: String,
    pub(crate) materialized_message_path: Option<String>,
    pub(crate) error_message: Option<String>,
    pub(crate) created_at_unix_nanos: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WalOperationState {
    pub(crate) wal_id: String,
    pub(crate) operation_id: String,
    pub(crate) operation_kind: String,
    pub(crate) status: String,
    pub(crate) source: String,
    pub(crate) source_ingest_id: Option<String>,
    pub(crate) requested_at_unix_nanos: i64,
    pub(crate) applied_at_unix_nanos: Option<i64>,
    pub(crate) payload_json: String,
    pub(crate) error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WalDocumentState {
    pub(crate) wal_id: String,
    pub(crate) document_path: String,
    pub(crate) document_kind: String,
    pub(crate) change_kind: String,
    pub(crate) content_hash_before: Option<String>,
    pub(crate) content_hash_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WalEffectState {
    pub(crate) wal_id: String,
    pub(crate) effect_kind: String,
    pub(crate) effect_payload_json: String,
}

impl BuildState {
    pub(crate) fn load(root: &Path) -> Result<Self> {
        let db_path = state_db_path(root);
        if !db_path.exists() {
            return Ok(Self::default());
        }

        let connection = open_state_connection(&db_path)?;
        ensure_schema(&connection)?;

        let diagnostics = load_source_diagnostics(&connection)?;
        let sources = load_sources(&connection, &diagnostics)?;
        let rendered_pages = load_rendered_pages(&connection)?;
        let copied_assets = load_copied_assets(&connection)?;
        let knowledge_mirror = load_knowledge_mirror(&connection)?;

        Ok(Self {
            sources,
            rendered_pages,
            copied_assets,
            knowledge_mirror,
        })
    }

    pub(crate) fn save(&self, root: &Path) -> Result<()> {
        let state_dir = state_dir(root);
        fs::create_dir_all(&state_dir)?;
        let prior = Self::load(root)?;
        if prior.sources == self.sources
            && prior.rendered_pages == self.rendered_pages
            && prior.copied_assets == self.copied_assets
            && prior.knowledge_mirror == self.knowledge_mirror
        {
            return Ok(());
        }

        let mut connection = open_state_connection(&state_db_path(root))?;
        ensure_schema(&connection)?;
        let transaction = connection.transaction()?;
        save_sources(&transaction, &prior.sources, &self.sources)?;
        save_rendered_pages(&transaction, &prior.rendered_pages, &self.rendered_pages)?;
        save_copied_assets(&transaction, &prior.copied_assets, &self.copied_assets)?;
        save_knowledge_mirror(
            &transaction,
            prior.knowledge_mirror.as_ref(),
            self.knowledge_mirror.as_ref(),
        )?;
        transaction.commit()?;
        Ok(())
    }
}

pub(crate) fn begin_update_operation(
    root: &Path,
    operation_kind: &str,
    metadata_json: &str,
) -> Result<String> {
    begin_wal_operation(root, operation_kind, "system", None, metadata_json)
}

pub(crate) fn begin_wal_operation(
    root: &Path,
    operation_kind: &str,
    source: &str,
    source_ingest_id: Option<&str>,
    payload_json: &str,
) -> Result<String> {
    let state_dir = state_dir(root);
    fs::create_dir_all(&state_dir)?;
    let connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    let operation_id = format!(
        "{}-{}",
        operation_kind,
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );
    let requested_at = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    connection.execute(
        "INSERT INTO wal_operations (
            wal_id, operation_id, operation_kind, status, source, source_ingest_id,
            requested_at_unix_nanos, payload_json
         ) VALUES (?1, ?2, ?3, 'pending', ?4, ?5, ?6, ?7)",
        params![
            format!("wal-{operation_id}"),
            operation_id,
            operation_kind,
            source,
            source_ingest_id,
            requested_at,
            payload_json
        ],
    )?;
    Ok(operation_id)
}

pub(crate) fn complete_update_operation(
    root: &Path,
    operation_id: &str,
    documents: &[UpdateDocumentState],
) -> Result<()> {
    complete_wal_operation(
        root,
        operation_id,
        documents,
        &[WalEffectState {
            wal_id: format!("wal-{operation_id}"),
            effect_kind: "mirror_invalidated".to_string(),
            effect_payload_json: "{\"mirror\":\"unified_knowledge\"}".to_string(),
        }],
        true,
    )
}

pub(crate) fn complete_wal_operation(
    root: &Path,
    operation_id: &str,
    documents: &[UpdateDocumentState],
    effects: &[WalEffectState],
    invalidate_mirror: bool,
) -> Result<()> {
    let state_dir = state_dir(root);
    fs::create_dir_all(&state_dir)?;
    let mut connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    let transaction = connection.transaction()?;
    if invalidate_mirror {
        transaction.execute(
            "DELETE FROM knowledge_mirror WHERE mirror_name = 'unified_knowledge'",
            [],
        )?;
    }
    save_wal_documents(&transaction, &format!("wal-{operation_id}"), documents)?;
    save_wal_effects(&transaction, &format!("wal-{operation_id}"), effects)?;
    transaction.execute(
        "UPDATE wal_operations
         SET status = 'applied',
             applied_at_unix_nanos = ?2,
             error_message = NULL
         WHERE wal_id = ?1",
        params![
            format!("wal-{operation_id}"),
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ],
    )?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn fail_update_operation(
    root: &Path,
    operation_id: &str,
    error_message: &str,
) -> Result<()> {
    let state_dir = state_dir(root);
    fs::create_dir_all(&state_dir)?;
    let connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    connection.execute(
        "UPDATE wal_operations
         SET status = 'failed',
             applied_at_unix_nanos = ?2,
             error_message = ?3
         WHERE wal_id = ?1",
        params![
            format!("wal-{operation_id}"),
            Utc::now().timestamp_nanos_opt().unwrap_or_default(),
            error_message
        ],
    )?;
    Ok(())
}

pub(crate) fn attach_ingest_to_wal(root: &Path, operation_id: &str, ingest_id: &str) -> Result<()> {
    let connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    connection.execute(
        "UPDATE wal_operations
         SET source = 'ingest',
             source_ingest_id = ?2
         WHERE operation_id = ?1",
        params![operation_id, ingest_id],
    )?;
    Ok(())
}

pub(crate) fn append_ingest_event(root: &Path, event: &IngestEventState) -> Result<()> {
    let state_dir = state_dir(root);
    fs::create_dir_all(&state_dir)?;
    let connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    connection.execute(
        "INSERT INTO ingest_events (
            ingest_id, session_id, turn_id, source, speaker, role, timestamp,
            raw_text, attachments_json, status, materialized_message_path,
            error_message, created_at_unix_nanos
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            event.ingest_id,
            event.session_id,
            event.turn_id,
            event.source,
            event.speaker,
            event.role,
            event.timestamp,
            event.raw_text,
            event.attachments_json,
            event.status,
            event.materialized_message_path,
            event.error_message,
            event.created_at_unix_nanos
        ],
    )?;
    Ok(())
}

pub(crate) fn complete_ingest_event(
    root: &Path,
    ingest_id: &str,
    materialized_message_path: Option<&str>,
) -> Result<()> {
    let connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    connection.execute(
        "UPDATE ingest_events
         SET status = 'materialized',
             materialized_message_path = ?2,
             error_message = NULL
         WHERE ingest_id = ?1",
        params![ingest_id, materialized_message_path],
    )?;
    Ok(())
}

pub(crate) fn fail_ingest_event(root: &Path, ingest_id: &str, error_message: &str) -> Result<()> {
    let connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    connection.execute(
        "UPDATE ingest_events
         SET status = 'failed',
             error_message = ?2
         WHERE ingest_id = ?1",
        params![ingest_id, error_message],
    )?;
    Ok(())
}

pub(crate) fn save_knowledge_proposal(
    root: &Path,
    proposal: &KnowledgeProposalState,
    conflicts: &[ProposalConflictState],
) -> Result<()> {
    let state_dir = state_dir(root);
    fs::create_dir_all(&state_dir)?;
    let mut connection = open_state_connection(&state_db_path(root))?;
    ensure_schema(&connection)?;
    let transaction = connection.transaction()?;
    transaction.execute(
        "INSERT INTO knowledge_proposals (
            proposal_id, operation_id, proposal_kind, status, source_document_path,
            target_path, summary, created_at_unix_nanos
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(proposal_id) DO UPDATE SET
            operation_id = excluded.operation_id,
            proposal_kind = excluded.proposal_kind,
            status = excluded.status,
            source_document_path = excluded.source_document_path,
            target_path = excluded.target_path,
            summary = excluded.summary,
            created_at_unix_nanos = excluded.created_at_unix_nanos",
        params![
            proposal.proposal_id,
            proposal.operation_id,
            proposal.proposal_kind,
            proposal.status,
            proposal.source_document_path,
            proposal.target_path,
            proposal.summary,
            proposal.created_at_unix_nanos
        ],
    )?;
    transaction.execute(
        "DELETE FROM proposal_conflicts WHERE proposal_id = ?1",
        [proposal.proposal_id.as_str()],
    )?;
    for conflict in conflicts {
        transaction.execute(
            "INSERT INTO proposal_conflicts (
                proposal_id, candidate_document_id, candidate_path, conflict_kind,
                shared_entities_json, shared_events_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                conflict.proposal_id,
                conflict.candidate_document_id,
                conflict.candidate_path,
                conflict.conflict_kind,
                conflict.shared_entities_json,
                conflict.shared_events_json
            ],
        )?;
    }
    save_wal_effects(
        &transaction,
        &format!("wal-{}", proposal.operation_id),
        &[WalEffectState {
            wal_id: format!("wal-{}", proposal.operation_id),
            effect_kind: "proposal_created".to_string(),
            effect_payload_json: format!("{{\"proposal_id\":\"{}\"}}", proposal.proposal_id),
        }],
    )?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn load_knowledge_proposals(
    root: &Path,
) -> Result<(Vec<KnowledgeProposalState>, Vec<ProposalConflictState>)> {
    let db_path = state_db_path(root);
    if !db_path.exists() {
        return Ok((Vec::new(), Vec::new()));
    }
    let connection = open_state_connection(&db_path)?;
    ensure_schema(&connection)?;

    let mut proposal_statement = connection.prepare(
        "SELECT proposal_id, operation_id, proposal_kind, status, source_document_path,
                target_path, summary, created_at_unix_nanos
         FROM knowledge_proposals
         ORDER BY created_at_unix_nanos, proposal_id",
    )?;
    let proposals = proposal_statement
        .query_map([], |row| {
            Ok(KnowledgeProposalState {
                proposal_id: row.get(0)?,
                operation_id: row.get(1)?,
                proposal_kind: row.get(2)?,
                status: row.get(3)?,
                source_document_path: row.get(4)?,
                target_path: row.get(5)?,
                summary: row.get(6)?,
                created_at_unix_nanos: row.get(7)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let mut conflict_statement = connection.prepare(
        "SELECT proposal_id, candidate_document_id, candidate_path, conflict_kind,
                shared_entities_json, shared_events_json
         FROM proposal_conflicts
         ORDER BY proposal_id, candidate_path",
    )?;
    let conflicts = conflict_statement
        .query_map([], |row| {
            Ok(ProposalConflictState {
                proposal_id: row.get(0)?,
                candidate_document_id: row.get(1)?,
                candidate_path: row.get(2)?,
                conflict_kind: row.get(3)?,
                shared_entities_json: row.get(4)?,
                shared_events_json: row.get(5)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    Ok((proposals, conflicts))
}

pub(crate) fn load_ingest_events(root: &Path) -> Result<Vec<IngestEventState>> {
    let db_path = state_db_path(root);
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let connection = open_state_connection(&db_path)?;
    ensure_schema(&connection)?;
    let mut statement = connection.prepare(
        "SELECT ingest_id, session_id, turn_id, source, speaker, role, timestamp,
                raw_text, attachments_json, status, materialized_message_path,
                error_message, created_at_unix_nanos
         FROM ingest_events
         ORDER BY created_at_unix_nanos, ingest_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(IngestEventState {
            ingest_id: row.get(0)?,
            session_id: row.get(1)?,
            turn_id: row.get(2)?,
            source: row.get(3)?,
            speaker: row.get(4)?,
            role: row.get(5)?,
            timestamp: row.get(6)?,
            raw_text: row.get(7)?,
            attachments_json: row.get(8)?,
            status: row.get(9)?,
            materialized_message_path: row.get(10)?,
            error_message: row.get(11)?,
            created_at_unix_nanos: row.get(12)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(TemboError::from)
}

pub(crate) fn load_wal_operations(root: &Path) -> Result<Vec<WalOperationState>> {
    let db_path = state_db_path(root);
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let connection = open_state_connection(&db_path)?;
    ensure_schema(&connection)?;
    let mut statement = connection.prepare(
        "SELECT wal_id, operation_id, operation_kind, status, source, source_ingest_id,
                requested_at_unix_nanos, applied_at_unix_nanos, payload_json, error_message
         FROM wal_operations
         ORDER BY requested_at_unix_nanos, wal_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(WalOperationState {
            wal_id: row.get(0)?,
            operation_id: row.get(1)?,
            operation_kind: row.get(2)?,
            status: row.get(3)?,
            source: row.get(4)?,
            source_ingest_id: row.get(5)?,
            requested_at_unix_nanos: row.get(6)?,
            applied_at_unix_nanos: row.get(7)?,
            payload_json: row.get(8)?,
            error_message: row.get(9)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(TemboError::from)
}

pub(crate) fn load_wal_documents(root: &Path) -> Result<Vec<WalDocumentState>> {
    let db_path = state_db_path(root);
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let connection = open_state_connection(&db_path)?;
    ensure_schema(&connection)?;
    let mut statement = connection.prepare(
        "SELECT wal_id, document_path, document_kind, change_kind, content_hash_before, content_hash_after
         FROM wal_documents
         ORDER BY wal_id, document_path",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(WalDocumentState {
            wal_id: row.get(0)?,
            document_path: row.get(1)?,
            document_kind: row.get(2)?,
            change_kind: row.get(3)?,
            content_hash_before: row.get(4)?,
            content_hash_after: row.get(5)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(TemboError::from)
}

pub(crate) fn load_wal_effects(root: &Path) -> Result<Vec<WalEffectState>> {
    let db_path = state_db_path(root);
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let connection = open_state_connection(&db_path)?;
    ensure_schema(&connection)?;
    let mut statement = connection.prepare(
        "SELECT wal_id, effect_kind, effect_payload_json
         FROM wal_effects
         ORDER BY wal_id, effect_kind",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(WalEffectState {
            wal_id: row.get(0)?,
            effect_kind: row.get(1)?,
            effect_payload_json: row.get(2)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(TemboError::from)
}

impl Default for SourceStateEntry {
    fn default() -> Self {
        Self {
            file_size_bytes: 0,
            modified_unix_nanos: None,
            content_hash: String::new(),
            parsed: ParsedFile {
                relative_path: String::new(),
                title: String::new(),
                mime_type: String::new(),
                entity_type: EntityType::Note,
                content_hash: String::new(),
                tags: Vec::new(),
                aliases: Vec::new(),
                date_days_since_epoch: None,
                metadata: BTreeMap::new(),
                references: Vec::new(),
                content_raw: None,
                asset: None,
            },
            diagnostics: Vec::new(),
        }
    }
}

impl SourceStateEntry {
    pub(crate) fn from_parts(
        metadata: &fs::Metadata,
        parsed: ParsedFile,
        diagnostics: Vec<BuildDiagnostic>,
    ) -> Self {
        Self {
            file_size_bytes: metadata.len(),
            modified_unix_nanos: modified_unix_nanos(metadata),
            content_hash: parsed.content_hash.clone(),
            parsed,
            diagnostics,
        }
    }

    pub(crate) fn metadata_matches(&self, metadata: &fs::Metadata) -> bool {
        self.file_size_bytes == metadata.len()
            && self.modified_unix_nanos == modified_unix_nanos(metadata)
    }
}

pub(crate) fn compute_scan_state_delta(
    prior_sources: &BTreeMap<String, SourceStateEntry>,
    next_sources: &BTreeMap<String, SourceStateEntry>,
) -> Result<ScanStateDelta> {
    let prior_batch = source_summary_batch(
        &prior_sources
            .iter()
            .map(|(path, entry)| (path.as_str(), entry.content_hash.as_str()))
            .collect::<Vec<_>>(),
    )?;
    let next_batch = source_summary_batch(
        &next_sources
            .iter()
            .map(|(path, entry)| (path.as_str(), entry.content_hash.as_str()))
            .collect::<Vec<_>>(),
    )?;

    let context = datafusion::prelude::SessionContext::new();
    context.register_batch("prior_sources", prior_batch)?;
    context.register_batch("next_sources", next_batch)?;
    let batches = run_df_collect(
        &context,
        "SELECT \
            CAST(SUM(CASE WHEN prior.relative_path IS NULL THEN 1 ELSE 0 END) AS BIGINT) AS added, \
            CAST(SUM(CASE WHEN prior.relative_path IS NOT NULL AND prior.content_hash = next.content_hash THEN 1 ELSE 0 END) AS BIGINT) AS unchanged, \
            CAST(SUM(CASE WHEN prior.relative_path IS NOT NULL AND prior.content_hash <> next.content_hash THEN 1 ELSE 0 END) AS BIGINT) AS changed, \
            (SELECT CAST(COUNT(*) AS BIGINT) \
             FROM prior_sources p \
             LEFT JOIN next_sources n ON n.relative_path = p.relative_path \
             WHERE n.relative_path IS NULL) AS deleted \
         FROM next_sources next \
         LEFT JOIN prior_sources prior ON prior.relative_path = next.relative_path",
    )?;
    let batch = batches.first().ok_or_else(|| {
        TemboError::InvalidVaultOperation(
            "scan state delta query did not return a result batch".to_string(),
        )
    })?;
    let added = int64_array(batch, 0)?;
    let unchanged = int64_array(batch, 1)?;
    let changed = int64_array(batch, 2)?;
    let deleted = int64_array(batch, 3)?;
    Ok(ScanStateDelta {
        added: scalar_count(added, 0)?,
        unchanged: scalar_count(unchanged, 0)?,
        changed: scalar_count(changed, 0)?,
        deleted: scalar_count(deleted, 0)?,
    })
}

pub(crate) fn deleted_render_output_paths(
    prior_rendered_pages: &BTreeMap<String, RenderedPageState>,
    current_note_paths: &BTreeSet<String>,
) -> Result<Vec<String>> {
    deleted_output_paths(
        rendered_output_batch(
            &prior_rendered_pages
                .iter()
                .map(|(path, state)| (path.as_str(), state.output_path.as_str()))
                .collect::<Vec<_>>(),
        )?,
        current_path_batch(
            &current_note_paths
                .iter()
                .map(|path| path.as_str())
                .collect::<Vec<_>>(),
        )?,
        "prior_outputs",
        "current_paths",
    )
}

pub(crate) fn deleted_asset_output_paths(
    prior_assets: &BTreeMap<String, CopiedAssetState>,
    current_assets: &BTreeMap<String, CopiedAssetState>,
) -> Result<Vec<String>> {
    deleted_output_paths(
        rendered_output_batch(
            &prior_assets
                .iter()
                .map(|(path, state)| (path.as_str(), state.output_path.as_str()))
                .collect::<Vec<_>>(),
        )?,
        current_path_batch(
            &current_assets
                .keys()
                .map(|path| path.as_str())
                .collect::<Vec<_>>(),
        )?,
        "prior_outputs",
        "current_paths",
    )
}

fn deleted_output_paths(
    prior_batch: RecordBatch,
    current_batch: RecordBatch,
    prior_table: &str,
    current_table: &str,
) -> Result<Vec<String>> {
    let context = datafusion::prelude::SessionContext::new();
    context.register_batch(prior_table, prior_batch)?;
    context.register_batch(current_table, current_batch)?;
    let batches = run_df_collect(
        &context,
        &format!(
            "SELECT prior.output_path \
             FROM {prior_table} prior \
             LEFT JOIN {current_table} current \
               ON current.source_path = prior.source_path \
             WHERE current.source_path IS NULL \
             ORDER BY prior.output_path"
        ),
    )?;
    let mut outputs = Vec::new();
    for batch in batches {
        let values = string_array(&batch, 0)?;
        for row in 0..batch.num_rows() {
            outputs.push(required_string(values, row)?);
        }
    }
    Ok(outputs)
}

fn open_state_connection(path: &Path) -> Result<Connection> {
    let connection = Connection::open(path)?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    connection.pragma_update(None, "temp_store", "MEMORY")?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    Ok(connection)
}

fn ensure_schema(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS sources (
            source_path TEXT PRIMARY KEY,
            file_size_bytes INTEGER NOT NULL,
            modified_unix_nanos INTEGER,
            content_hash TEXT NOT NULL,
            title TEXT NOT NULL,
            mime_type TEXT NOT NULL,
            entity_type TEXT NOT NULL,
            tags_json TEXT NOT NULL,
            aliases_json TEXT NOT NULL,
            date_days_since_epoch INTEGER,
            metadata_json TEXT NOT NULL,
            references_json TEXT NOT NULL,
            content_raw TEXT,
            asset_json TEXT
        );
        CREATE TABLE IF NOT EXISTS source_diagnostics (
            source_path TEXT NOT NULL,
            diagnostic_index INTEGER NOT NULL,
            severity TEXT NOT NULL,
            kind TEXT NOT NULL,
            raw_target TEXT,
            message TEXT NOT NULL,
            PRIMARY KEY (source_path, diagnostic_index),
            FOREIGN KEY(source_path) REFERENCES sources(source_path) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS rendered_pages (
            source_path TEXT PRIMARY KEY,
            output_path TEXT NOT NULL,
            source_content_hash TEXT NOT NULL,
            render_fingerprint TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS rendered_page_backlinks (
            source_path TEXT NOT NULL,
            backlink_index INTEGER NOT NULL,
            backlink_source TEXT NOT NULL,
            PRIMARY KEY (source_path, backlink_index),
            FOREIGN KEY(source_path) REFERENCES rendered_pages(source_path) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS copied_assets (
            source_path TEXT PRIMARY KEY,
            output_path TEXT NOT NULL,
            source_content_hash TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS knowledge_mirror (
            mirror_name TEXT PRIMARY KEY,
            fingerprint TEXT NOT NULL,
            generated_at_unix_nanos INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS ingest_events (
            ingest_id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            turn_id TEXT NOT NULL,
            source TEXT NOT NULL,
            speaker TEXT NOT NULL,
            role TEXT NOT NULL,
            timestamp TEXT,
            raw_text TEXT NOT NULL,
            attachments_json TEXT NOT NULL,
            status TEXT NOT NULL,
            materialized_message_path TEXT,
            error_message TEXT,
            created_at_unix_nanos INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS wal_operations (
            wal_id TEXT PRIMARY KEY,
            operation_id TEXT NOT NULL UNIQUE,
            operation_kind TEXT NOT NULL,
            status TEXT NOT NULL,
            source TEXT NOT NULL,
            source_ingest_id TEXT,
            requested_at_unix_nanos INTEGER NOT NULL,
            applied_at_unix_nanos INTEGER,
            payload_json TEXT NOT NULL,
            error_message TEXT
        );
        CREATE TABLE IF NOT EXISTS wal_documents (
            wal_id TEXT NOT NULL,
            document_path TEXT NOT NULL,
            document_kind TEXT NOT NULL,
            change_kind TEXT NOT NULL,
            content_hash_before TEXT,
            content_hash_after TEXT,
            PRIMARY KEY (wal_id, document_path)
        );
        CREATE TABLE IF NOT EXISTS wal_effects (
            wal_id TEXT NOT NULL,
            effect_kind TEXT NOT NULL,
            effect_payload_json TEXT NOT NULL,
            PRIMARY KEY (wal_id, effect_kind)
        );
        CREATE TABLE IF NOT EXISTS knowledge_proposals (
            proposal_id TEXT PRIMARY KEY,
            operation_id TEXT NOT NULL,
            proposal_kind TEXT NOT NULL,
            status TEXT NOT NULL,
            source_document_path TEXT NOT NULL,
            target_path TEXT,
            summary TEXT NOT NULL,
            created_at_unix_nanos INTEGER NOT NULL,
            FOREIGN KEY(operation_id) REFERENCES wal_operations(operation_id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS proposal_conflicts (
            proposal_id TEXT NOT NULL,
            candidate_document_id TEXT NOT NULL,
            candidate_path TEXT NOT NULL,
            conflict_kind TEXT NOT NULL,
            shared_entities_json TEXT NOT NULL,
            shared_events_json TEXT NOT NULL,
            PRIMARY KEY (proposal_id, candidate_document_id),
            FOREIGN KEY(proposal_id) REFERENCES knowledge_proposals(proposal_id) ON DELETE CASCADE
        );",
    )?;
    Ok(())
}

fn load_knowledge_mirror(connection: &Connection) -> Result<Option<KnowledgeMirrorState>> {
    let mut statement = connection.prepare(
        "SELECT fingerprint, generated_at_unix_nanos
         FROM knowledge_mirror
         WHERE mirror_name = 'unified_knowledge'",
    )?;
    let mut rows = statement.query([])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    Ok(Some(KnowledgeMirrorState {
        fingerprint: row.get(0)?,
        generated_at_unix_nanos: row.get(1)?,
    }))
}

fn load_source_diagnostics(
    connection: &Connection,
) -> Result<BTreeMap<String, Vec<BuildDiagnostic>>> {
    let mut statement = connection.prepare(
        "SELECT source_path, diagnostic_index, severity, kind, raw_target, message
         FROM source_diagnostics
         ORDER BY source_path, diagnostic_index",
    )?;
    let rows = statement.query_map([], |row| {
        let source_path: String = row.get(0)?;
        let _diagnostic_index: i32 = row.get(1)?;
        let severity: String = row.get(2)?;
        let kind: String = row.get(3)?;
        let raw_target: Option<String> = row.get(4)?;
        let message: String = row.get(5)?;
        Ok((
            source_path.clone(),
            BuildDiagnostic {
                severity: parse_diagnostic_severity(severity).map_err(to_sql_error)?,
                kind: parse_diagnostic_kind(kind).map_err(to_sql_error)?,
                source_path,
                raw_target,
                message,
            },
        ))
    })?;

    let mut grouped = BTreeMap::<String, Vec<BuildDiagnostic>>::new();
    for row in rows {
        let (source_path, diagnostic) = row?;
        grouped.entry(source_path).or_default().push(diagnostic);
    }
    Ok(grouped)
}

fn load_sources(
    connection: &Connection,
    diagnostics: &BTreeMap<String, Vec<BuildDiagnostic>>,
) -> Result<BTreeMap<String, SourceStateEntry>> {
    let mut statement = connection.prepare(
        "SELECT source_path, file_size_bytes, modified_unix_nanos, content_hash, title, mime_type,
                entity_type, tags_json, aliases_json, date_days_since_epoch, metadata_json,
                references_json, content_raw, asset_json
         FROM sources
         ORDER BY source_path",
    )?;
    let rows = statement.query_map([], |row| {
        let source_path: String = row.get(0)?;
        let file_size_bytes: i64 = row.get(1)?;
        let modified_unix_nanos: Option<i64> = row.get(2)?;
        let content_hash: String = row.get(3)?;
        let title: String = row.get(4)?;
        let mime_type: String = row.get(5)?;
        let entity_type: String = row.get(6)?;
        let tags_json: String = row.get(7)?;
        let aliases_json: String = row.get(8)?;
        let date_days_since_epoch: Option<i32> = row.get(9)?;
        let metadata_json: String = row.get(10)?;
        let references_json: String = row.get(11)?;
        let content_raw: Option<String> = row.get(12)?;
        let asset_json: Option<String> = row.get(13)?;
        Ok((
            source_path,
            file_size_bytes,
            modified_unix_nanos,
            content_hash,
            title,
            mime_type,
            entity_type,
            tags_json,
            aliases_json,
            date_days_since_epoch,
            metadata_json,
            references_json,
            content_raw,
            asset_json,
        ))
    })?;

    let mut entries = BTreeMap::new();
    for row in rows {
        let (
            source_path,
            file_size_bytes,
            modified_unix_nanos,
            content_hash,
            title,
            mime_type,
            entity_type,
            tags_json,
            aliases_json,
            date_days_since_epoch,
            metadata_json,
            references_json,
            content_raw,
            asset_json,
        ) = row?;
        let parsed = ParsedFile {
            relative_path: source_path.clone(),
            title,
            mime_type,
            entity_type: parse_entity_type(entity_type)?,
            content_hash: content_hash.clone(),
            tags: parse_string_vec_json(&tags_json)?,
            aliases: parse_string_vec_json(&aliases_json)?,
            date_days_since_epoch,
            metadata: parse_metadata_json(metadata_json)?,
            references: parse_references_json(&references_json)?,
            content_raw,
            asset: parse_asset_json(asset_json)?,
        };
        entries.insert(
            source_path.clone(),
            SourceStateEntry {
                file_size_bytes: u64::try_from(file_size_bytes).map_err(|_| {
                    TemboError::InvalidVaultOperation(
                        "sqlite sources.file_size_bytes contains a negative value".to_string(),
                    )
                })?,
                modified_unix_nanos: modified_unix_nanos
                    .and_then(|value| u64::try_from(value).ok()),
                content_hash,
                parsed,
                diagnostics: diagnostics.get(&source_path).cloned().unwrap_or_default(),
            },
        );
    }
    Ok(entries)
}

fn load_rendered_pages(connection: &Connection) -> Result<BTreeMap<String, RenderedPageState>> {
    let mut backlinks_statement = connection.prepare(
        "SELECT source_path, backlink_source
         FROM rendered_page_backlinks
         ORDER BY source_path, backlink_index",
    )?;
    let backlink_rows = backlinks_statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut backlinks = BTreeMap::<String, Vec<String>>::new();
    for row in backlink_rows {
        let (source_path, backlink_source) = row?;
        backlinks
            .entry(source_path)
            .or_default()
            .push(backlink_source);
    }

    let mut statement = connection.prepare(
        "SELECT source_path, output_path, source_content_hash, render_fingerprint
         FROM rendered_pages
         ORDER BY source_path",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut entries = BTreeMap::new();
    for row in rows {
        let (source_path, output_path, source_content_hash, render_fingerprint) = row?;
        entries.insert(
            source_path.clone(),
            RenderedPageState {
                output_path,
                source_content_hash,
                render_fingerprint,
                backlink_sources: backlinks.remove(&source_path).unwrap_or_default(),
            },
        );
    }
    Ok(entries)
}

fn load_copied_assets(connection: &Connection) -> Result<BTreeMap<String, CopiedAssetState>> {
    let mut statement = connection.prepare(
        "SELECT source_path, output_path, source_content_hash
         FROM copied_assets
         ORDER BY source_path",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut entries = BTreeMap::new();
    for row in rows {
        let (source_path, output_path, source_content_hash) = row?;
        entries.insert(
            source_path,
            CopiedAssetState {
                output_path,
                source_content_hash,
            },
        );
    }
    Ok(entries)
}

fn save_sources(
    transaction: &Transaction<'_>,
    prior_sources: &BTreeMap<String, SourceStateEntry>,
    next_sources: &BTreeMap<String, SourceStateEntry>,
) -> Result<()> {
    for source_path in prior_sources
        .keys()
        .filter(|key| !next_sources.contains_key(*key))
    {
        transaction.execute("DELETE FROM sources WHERE source_path = ?", [source_path])?;
    }

    for (source_path, entry) in next_sources {
        let changed = prior_sources.get(source_path) != Some(entry);
        if !changed {
            continue;
        }
        transaction.execute(
            "INSERT INTO sources (
                source_path, file_size_bytes, modified_unix_nanos, content_hash, title, mime_type,
                entity_type, tags_json, aliases_json, date_days_since_epoch, metadata_json,
                references_json, content_raw, asset_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(source_path) DO UPDATE SET
                file_size_bytes = excluded.file_size_bytes,
                modified_unix_nanos = excluded.modified_unix_nanos,
                content_hash = excluded.content_hash,
                title = excluded.title,
                mime_type = excluded.mime_type,
                entity_type = excluded.entity_type,
                tags_json = excluded.tags_json,
                aliases_json = excluded.aliases_json,
                date_days_since_epoch = excluded.date_days_since_epoch,
                metadata_json = excluded.metadata_json,
                references_json = excluded.references_json,
                content_raw = excluded.content_raw,
                asset_json = excluded.asset_json",
            params![
                source_path,
                i64::try_from(entry.file_size_bytes).map_err(|_| {
                    TemboError::InvalidVaultOperation(
                        "source file_size_bytes exceeds sqlite INTEGER range".to_string(),
                    )
                })?,
                entry
                    .modified_unix_nanos
                    .map(i64::try_from)
                    .transpose()
                    .map_err(|_| {
                        TemboError::InvalidVaultOperation(
                            "modified_unix_nanos exceeds sqlite INTEGER range".to_string(),
                        )
                    })?,
                entry.content_hash,
                entry.parsed.title,
                entry.parsed.mime_type,
                entry.parsed.entity_type.as_str(),
                string_vec_json(&entry.parsed.tags)?,
                string_vec_json(&entry.parsed.aliases)?,
                entry.parsed.date_days_since_epoch,
                metadata_json(&entry.parsed.metadata),
                references_json(&entry.parsed.references)?,
                entry.parsed.content_raw,
                asset_json(&entry.parsed.asset)?,
            ],
        )?;
        transaction.execute(
            "DELETE FROM source_diagnostics WHERE source_path = ?",
            [source_path],
        )?;
        for (index, diagnostic) in entry.diagnostics.iter().enumerate() {
            transaction.execute(
                "INSERT INTO source_diagnostics (
                    source_path, diagnostic_index, severity, kind, raw_target, message
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    source_path,
                    i32::try_from(index).map_err(|_| {
                        TemboError::InvalidVaultOperation(
                            "diagnostic index exceeds sqlite INTEGER range".to_string(),
                        )
                    })?,
                    diagnostic_severity_str(diagnostic.severity),
                    diagnostic_kind_str(diagnostic.kind),
                    diagnostic.raw_target,
                    diagnostic.message,
                ],
            )?;
        }
    }
    Ok(())
}

fn save_rendered_pages(
    transaction: &Transaction<'_>,
    prior_pages: &BTreeMap<String, RenderedPageState>,
    next_pages: &BTreeMap<String, RenderedPageState>,
) -> Result<()> {
    for source_path in prior_pages
        .keys()
        .filter(|key| !next_pages.contains_key(*key))
    {
        transaction.execute(
            "DELETE FROM rendered_pages WHERE source_path = ?",
            [source_path],
        )?;
    }

    for (source_path, entry) in next_pages {
        let changed = prior_pages.get(source_path) != Some(entry);
        if !changed {
            continue;
        }
        transaction.execute(
            "INSERT INTO rendered_pages (
                source_path, output_path, source_content_hash, render_fingerprint
             ) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source_path) DO UPDATE SET
                output_path = excluded.output_path,
                source_content_hash = excluded.source_content_hash,
                render_fingerprint = excluded.render_fingerprint",
            params![
                source_path,
                entry.output_path,
                entry.source_content_hash,
                entry.render_fingerprint,
            ],
        )?;
        transaction.execute(
            "DELETE FROM rendered_page_backlinks WHERE source_path = ?",
            [source_path],
        )?;
        for (index, backlink_source) in entry.backlink_sources.iter().enumerate() {
            transaction.execute(
                "INSERT INTO rendered_page_backlinks (
                    source_path, backlink_index, backlink_source
                 ) VALUES (?1, ?2, ?3)",
                params![
                    source_path,
                    i32::try_from(index).map_err(|_| {
                        TemboError::InvalidVaultOperation(
                            "backlink index exceeds sqlite INTEGER range".to_string(),
                        )
                    })?,
                    backlink_source,
                ],
            )?;
        }
    }
    Ok(())
}

fn save_copied_assets(
    transaction: &Transaction<'_>,
    prior_assets: &BTreeMap<String, CopiedAssetState>,
    next_assets: &BTreeMap<String, CopiedAssetState>,
) -> Result<()> {
    for source_path in prior_assets
        .keys()
        .filter(|key| !next_assets.contains_key(*key))
    {
        transaction.execute(
            "DELETE FROM copied_assets WHERE source_path = ?",
            [source_path],
        )?;
    }

    for (source_path, entry) in next_assets {
        let changed = prior_assets.get(source_path) != Some(entry);
        if !changed {
            continue;
        }
        transaction.execute(
            "INSERT INTO copied_assets (
                source_path, output_path, source_content_hash
             ) VALUES (?1, ?2, ?3)
             ON CONFLICT(source_path) DO UPDATE SET
                output_path = excluded.output_path,
                source_content_hash = excluded.source_content_hash",
            params![source_path, entry.output_path, entry.source_content_hash],
        )?;
    }
    Ok(())
}

fn save_knowledge_mirror(
    transaction: &Transaction<'_>,
    prior: Option<&KnowledgeMirrorState>,
    next: Option<&KnowledgeMirrorState>,
) -> Result<()> {
    if prior == next {
        return Ok(());
    }

    match next {
        Some(next) => {
            transaction.execute(
                "INSERT INTO knowledge_mirror (
                    mirror_name, fingerprint, generated_at_unix_nanos
                 ) VALUES ('unified_knowledge', ?1, ?2)
                 ON CONFLICT(mirror_name) DO UPDATE SET
                    fingerprint = excluded.fingerprint,
                    generated_at_unix_nanos = excluded.generated_at_unix_nanos",
                params![next.fingerprint, next.generated_at_unix_nanos],
            )?;
        }
        None => {
            transaction.execute(
                "DELETE FROM knowledge_mirror WHERE mirror_name = 'unified_knowledge'",
                [],
            )?;
        }
    }
    Ok(())
}

fn save_wal_documents(
    transaction: &Transaction<'_>,
    wal_id: &str,
    documents: &[UpdateDocumentState],
) -> Result<()> {
    transaction.execute("DELETE FROM wal_documents WHERE wal_id = ?1", [wal_id])?;
    for document in documents {
        transaction.execute(
            "INSERT INTO wal_documents (
                wal_id, document_path, document_kind, change_kind, content_hash_before, content_hash_after
             ) VALUES (?1, ?2, ?3, ?4, NULL, ?5)",
            params![
                wal_id,
                document.document_path,
                document.document_kind,
                document.change_kind,
                document.content_hash
            ],
        )?;
    }
    Ok(())
}

fn save_wal_effects(
    transaction: &Transaction<'_>,
    wal_id: &str,
    effects: &[WalEffectState],
) -> Result<()> {
    for effect in effects {
        transaction.execute(
            "INSERT INTO wal_effects (
                wal_id, effect_kind, effect_payload_json
             ) VALUES (?1, ?2, ?3)
             ON CONFLICT(wal_id, effect_kind) DO UPDATE SET
                effect_payload_json = excluded.effect_payload_json",
            params![wal_id, effect.effect_kind, effect.effect_payload_json],
        )?;
    }
    Ok(())
}

fn state_dir(root: &Path) -> PathBuf {
    root.join(STATE_DIR)
}

fn state_db_path(root: &Path) -> PathBuf {
    state_dir(root).join(STATE_DB_FILE)
}

fn string_vec_json(values: &[String]) -> Result<String> {
    serde_json::to_string(values).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "failed to serialize string vector for sqlite state: {error}"
        ))
    })
}

fn parse_string_vec_json(value: &str) -> Result<Vec<String>> {
    serde_json::from_str(value).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "sqlite state contains invalid string-vector json: {error}"
        ))
    })
}

fn references_json(values: &[(String, Option<String>)]) -> Result<String> {
    serde_json::to_string(values).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "failed to serialize references for sqlite state: {error}"
        ))
    })
}

fn parse_references_json(value: &str) -> Result<Vec<(String, Option<String>)>> {
    serde_json::from_str(value).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "sqlite state contains invalid references json: {error}"
        ))
    })
}

fn metadata_json(metadata: &BTreeMap<String, String>) -> String {
    serde_json::to_string(metadata).unwrap_or_else(|_| "{}".to_string())
}

fn parse_metadata_json(value: String) -> Result<BTreeMap<String, String>> {
    serde_json::from_str(&value).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "sqlite state contains invalid metadata json: {error}"
        ))
    })
}

fn asset_json(asset: &Option<AssetRow>) -> Result<Option<String>> {
    asset
        .as_ref()
        .map(|value| {
            serde_json::to_string(value).map_err(|error| {
                TemboError::InvalidVaultOperation(format!(
                    "failed to serialize asset for sqlite state: {error}"
                ))
            })
        })
        .transpose()
}

fn parse_asset_json(value: Option<String>) -> Result<Option<AssetRow>> {
    value
        .map(|raw| {
            serde_json::from_str(&raw).map_err(|error| {
                TemboError::InvalidVaultOperation(format!(
                    "sqlite state contains invalid asset json: {error}"
                ))
            })
        })
        .transpose()
}

fn source_summary_batch(rows: &[(&str, &str)]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("relative_path", DataType::Utf8, false),
        Field::new("content_hash", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter().map(|(path, _)| Some(*path)).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter().map(|(_, hash)| Some(*hash)).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn rendered_output_batch(rows: &[(&str, &str)]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("source_path", DataType::Utf8, false),
        Field::new("output_path", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter().map(|(path, _)| Some(*path)).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|(_, output)| Some(*output))
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn current_path_batch(rows: &[&str]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![Field::new(
        "source_path",
        DataType::Utf8,
        false,
    )]));
    let arrays: Vec<ArrayRef> = vec![Arc::new(StringArray::from(
        rows.iter().map(|path| Some(*path)).collect::<Vec<_>>(),
    ))];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn run_df_collect(
    context: &datafusion::prelude::SessionContext,
    sql: &str,
) -> Result<Vec<RecordBatch>> {
    if tokio::runtime::Handle::try_current().is_ok() {
        return std::thread::scope(|scope| {
            let sql = sql.to_string();
            scope
                .spawn(move || -> Result<Vec<RecordBatch>> {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?;
                    Ok(runtime.block_on(async {
                        let dataframe = context.sql(&sql).await?;
                        dataframe.collect().await
                    })?)
                })
                .join()
                .map_err(|_| {
                    TemboError::InvalidVaultOperation(
                        "state diff worker thread panicked".to_string(),
                    )
                })?
        });
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(runtime.block_on(async {
        let dataframe = context.sql(sql).await?;
        dataframe.collect().await
    })?)
}

fn string_array(batch: &RecordBatch, index: usize) -> Result<&StringArray> {
    batch
        .column(index)
        .as_any()
        .downcast_ref::<StringArray>()
        .ok_or_else(|| {
            TemboError::InvalidVaultOperation(
                "datafusion state diff returned an invalid string column".to_string(),
            )
        })
}

fn int64_array(batch: &RecordBatch, index: usize) -> Result<&Int64Array> {
    batch
        .column(index)
        .as_any()
        .downcast_ref::<Int64Array>()
        .ok_or_else(|| {
            TemboError::InvalidVaultOperation(
                "datafusion state diff returned an invalid int64 column".to_string(),
            )
        })
}

fn required_string(array: &StringArray, row: usize) -> Result<String> {
    if array.is_null(row) {
        return Err(TemboError::InvalidVaultOperation(
            "datafusion state diff returned null in a required string column".to_string(),
        ));
    }
    Ok(array.value(row).to_string())
}

fn scalar_count(array: &Int64Array, row: usize) -> Result<usize> {
    if array.is_null(row) {
        return Ok(0);
    }
    usize::try_from(array.value(row)).map_err(|_| {
        TemboError::InvalidVaultOperation(
            "state diff returned a negative count where only non-negative values are valid"
                .to_string(),
        )
    })
}

fn parse_entity_type(value: String) -> Result<EntityType> {
    match value.as_str() {
        "Note" => Ok(EntityType::Note),
        "Entity" => Ok(EntityType::Entity),
        "Model" => Ok(EntityType::Model),
        "Asset" => Ok(EntityType::Asset),
        _ => Err(TemboError::InvalidVaultOperation(format!(
            "sqlite state contains unknown entity type '{value}'"
        ))),
    }
}

fn diagnostic_severity_str(value: DiagnosticSeverity) -> &'static str {
    match value {
        DiagnosticSeverity::Warning => "warning",
        DiagnosticSeverity::Error => "error",
    }
}

fn diagnostic_kind_str(value: DiagnosticKind) -> &'static str {
    match value {
        DiagnosticKind::BrokenLink => "broken_link",
        DiagnosticKind::AmbiguousLink => "ambiguous_link",
        DiagnosticKind::CycleDetected => "cycle_detected",
        DiagnosticKind::InvalidFrontmatter => "invalid_frontmatter",
        DiagnosticKind::OrphanedAsset => "orphaned_asset",
        DiagnosticKind::BrokenEntity => "broken_entity",
        DiagnosticKind::UnsupportedFile => "unsupported_file",
    }
}

fn parse_diagnostic_severity(value: String) -> Result<DiagnosticSeverity> {
    match value.as_str() {
        "warning" => Ok(DiagnosticSeverity::Warning),
        "error" => Ok(DiagnosticSeverity::Error),
        _ => Err(TemboError::InvalidVaultOperation(format!(
            "sqlite state contains unknown diagnostic severity '{value}'"
        ))),
    }
}

fn parse_diagnostic_kind(value: String) -> Result<DiagnosticKind> {
    match value.as_str() {
        "broken_link" => Ok(DiagnosticKind::BrokenLink),
        "ambiguous_link" => Ok(DiagnosticKind::AmbiguousLink),
        "cycle_detected" => Ok(DiagnosticKind::CycleDetected),
        "invalid_frontmatter" => Ok(DiagnosticKind::InvalidFrontmatter),
        "orphaned_asset" => Ok(DiagnosticKind::OrphanedAsset),
        "broken_entity" => Ok(DiagnosticKind::BrokenEntity),
        "unsupported_file" => Ok(DiagnosticKind::UnsupportedFile),
        _ => Err(TemboError::InvalidVaultOperation(format!(
            "sqlite state contains unknown diagnostic kind '{value}'"
        ))),
    }
}

fn to_sql_error(error: TemboError) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(error.to_string())))
}

fn modified_unix_nanos(metadata: &fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
}

#[cfg(test)]
mod tests {
    use super::{
        BuildState, CopiedAssetState, RenderedPageState, SourceStateEntry,
        compute_scan_state_delta, deleted_asset_output_paths, deleted_render_output_paths,
        state_db_path,
    };
    use crate::diagnostics::BuildDiagnostic;
    use crate::domain::{AssetRow, EntityType, ParsedFile};
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn round_trips_sqlite_build_state() {
        let temp = tempdir().expect("tempdir");
        let mut state = BuildState::default();
        state.sources.insert(
            "notes/alpha.md".to_string(),
            SourceStateEntry {
                file_size_bytes: 128,
                modified_unix_nanos: Some(42),
                content_hash: "hash-a".to_string(),
                parsed: ParsedFile {
                    relative_path: "notes/alpha.md".to_string(),
                    title: "Alpha".to_string(),
                    mime_type: "text/markdown".to_string(),
                    entity_type: EntityType::Entity,
                    content_hash: "hash-a".to_string(),
                    tags: vec!["team".to_string()],
                    aliases: vec!["A".to_string()],
                    date_days_since_epoch: Some(12_345),
                    metadata: BTreeMap::from([("owner".to_string(), "board".to_string())]),
                    references: vec![("notes/beta.md".to_string(), Some("context".to_string()))],
                    content_raw: Some("# Alpha".to_string()),
                    asset: Some(AssetRow {
                        path: "assets/photo.png".to_string(),
                        mime_type: "image/png".to_string(),
                        file_size_bytes: 64,
                        img_width: Some(100),
                        img_height: Some(200),
                        pdf_page_count: None,
                        pdf_title: None,
                        exif_created: Some(99),
                    }),
                },
                diagnostics: vec![BuildDiagnostic::broken_link(
                    "notes/alpha.md".to_string(),
                    "Missing".to_string(),
                )],
            },
        );
        state.rendered_pages.insert(
            "notes/alpha.md".to_string(),
            RenderedPageState {
                output_path: "notes/alpha.html".to_string(),
                source_content_hash: "hash-a".to_string(),
                render_fingerprint: "render-v1".to_string(),
                backlink_sources: vec!["notes/beta.md".to_string()],
            },
        );
        state.copied_assets.insert(
            "assets/photo.png".to_string(),
            CopiedAssetState {
                output_path: "assets/photo.png".to_string(),
                source_content_hash: "hash-photo".to_string(),
            },
        );

        state.save(temp.path()).expect("save state");
        let loaded = BuildState::load(temp.path()).expect("load state");

        assert_eq!(loaded.sources.len(), 1);
        assert_eq!(loaded.rendered_pages.len(), 1);
        assert_eq!(loaded.copied_assets.len(), 1);
        let source = loaded.sources.get("notes/alpha.md").expect("source entry");
        assert_eq!(source.parsed.tags, vec!["team".to_string()]);
        assert_eq!(source.parsed.aliases, vec!["A".to_string()]);
        assert_eq!(
            source.parsed.references,
            vec![("notes/beta.md".to_string(), Some("context".to_string()))]
        );
        assert_eq!(source.diagnostics.len(), 1);
    }

    #[test]
    fn computes_scan_delta_via_state_tables() {
        let prior = BTreeMap::from([
            (
                "alpha.md".to_string(),
                SourceStateEntry {
                    content_hash: "same".to_string(),
                    ..SourceStateEntry::default()
                },
            ),
            (
                "beta.md".to_string(),
                SourceStateEntry {
                    content_hash: "old".to_string(),
                    ..SourceStateEntry::default()
                },
            ),
        ]);
        let next = BTreeMap::from([
            (
                "alpha.md".to_string(),
                SourceStateEntry {
                    content_hash: "same".to_string(),
                    ..SourceStateEntry::default()
                },
            ),
            (
                "beta.md".to_string(),
                SourceStateEntry {
                    content_hash: "new".to_string(),
                    ..SourceStateEntry::default()
                },
            ),
            (
                "gamma.md".to_string(),
                SourceStateEntry {
                    content_hash: "fresh".to_string(),
                    ..SourceStateEntry::default()
                },
            ),
        ]);

        let delta = compute_scan_state_delta(&prior, &next).expect("delta");
        assert_eq!(delta.added, 1);
        assert_eq!(delta.changed, 1);
        assert_eq!(delta.unchanged, 1);
        assert_eq!(delta.deleted, 0);
    }

    #[test]
    fn finds_deleted_render_outputs_via_state_tables() {
        let prior = BTreeMap::from([
            (
                "alpha.md".to_string(),
                RenderedPageState {
                    output_path: "alpha.html".to_string(),
                    source_content_hash: "a".to_string(),
                    render_fingerprint: "v1".to_string(),
                    backlink_sources: Vec::new(),
                },
            ),
            (
                "beta.md".to_string(),
                RenderedPageState {
                    output_path: "beta.html".to_string(),
                    source_content_hash: "b".to_string(),
                    render_fingerprint: "v1".to_string(),
                    backlink_sources: Vec::new(),
                },
            ),
        ]);
        let current = BTreeSet::from(["alpha.md".to_string()]);
        let deleted = deleted_render_output_paths(&prior, &current).expect("deleted outputs");
        assert_eq!(deleted, vec!["beta.html".to_string()]);
    }

    #[test]
    fn finds_deleted_asset_outputs_via_state_tables() {
        let prior = BTreeMap::from([
            (
                "images/a.png".to_string(),
                CopiedAssetState {
                    output_path: "images/a.png".to_string(),
                    source_content_hash: "a".to_string(),
                },
            ),
            (
                "images/b.png".to_string(),
                CopiedAssetState {
                    output_path: "images/b.png".to_string(),
                    source_content_hash: "b".to_string(),
                },
            ),
        ]);
        let current = BTreeMap::from([(
            "images/a.png".to_string(),
            CopiedAssetState {
                output_path: "images/a.png".to_string(),
                source_content_hash: "a".to_string(),
            },
        )]);
        let deleted = deleted_asset_output_paths(&prior, &current).expect("deleted assets");
        assert_eq!(deleted, vec!["images/b.png".to_string()]);
    }

    #[test]
    fn preserves_state_db_mtime_when_nothing_changes() {
        let temp = tempdir().expect("tempdir");
        let mut state = BuildState::default();
        state.sources.insert(
            "alpha.md".to_string(),
            SourceStateEntry {
                content_hash: "hash-a".to_string(),
                parsed: ParsedFile {
                    relative_path: "alpha.md".to_string(),
                    title: "Alpha".to_string(),
                    mime_type: "text/markdown".to_string(),
                    entity_type: EntityType::Note,
                    content_hash: "hash-a".to_string(),
                    tags: Vec::new(),
                    aliases: Vec::new(),
                    date_days_since_epoch: None,
                    metadata: BTreeMap::new(),
                    references: Vec::new(),
                    content_raw: Some("# Alpha".to_string()),
                    asset: None,
                },
                diagnostics: vec![BuildDiagnostic::invalid_frontmatter(
                    "alpha.md".to_string(),
                    "bad frontmatter".to_string(),
                )],
                ..SourceStateEntry::default()
            },
        );

        state.save(temp.path()).expect("initial save");
        let before = fs::metadata(state_db_path(temp.path()))
            .expect("state db metadata")
            .modified()
            .expect("mtime");

        thread::sleep(Duration::from_millis(5));
        state.save(temp.path()).expect("repeat save");
        let after = fs::metadata(state_db_path(temp.path()))
            .expect("state db metadata after")
            .modified()
            .expect("mtime after");

        assert_eq!(before, after);
    }
}
