use crate::build_state::{BuildState, KnowledgeMirrorState};
use crate::domain::VaultIndex;
use crate::error::{Result, TemboError};
use crate::knowledge::{
    DialogueCorpus, UnifiedKnowledgeRows, aliases_batch, benchmark_evidence_batch,
    benchmark_questions_batch, dialogues_batch, document_entities_batch, document_events_batch,
    document_sources_batch, document_tags_batch, document_time_spans_batch, documents_batch,
    entities_batch, events_batch, message_components_batch, messages_batch, participants_batch,
    sessions_batch, source_support_batch, time_spans_batch,
};
use chrono::Utc;
use datafusion::dataframe::DataFrameWriteOptions;
use datafusion::prelude::{ParquetReadOptions, SessionContext};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

const MIRROR_DIR: &str = ".tembo/mirror";
const TMP_DIR: &str = ".tembo/mirror-tmp";
const LOCK_FILE: &str = ".tembo/mirror.lock";
const LOCK_RETRY_LIMIT: usize = 200;
const LOCK_RETRY_DELAY_MS: u64 = 50;

pub(crate) async fn ensure_unified_knowledge_mirror(
    root: &Path,
    index: &VaultIndex,
    rows: &UnifiedKnowledgeRows,
    corpus: &DialogueCorpus,
) -> Result<()> {
    let fingerprint = unified_knowledge_fingerprint(index);
    let state = BuildState::load(root)?;

    if state
        .knowledge_mirror
        .as_ref()
        .is_some_and(|mirror| mirror.fingerprint == fingerprint)
        && mirror_layout_complete(root)
    {
        return Ok(());
    }

    let _lock = acquire_mirror_lock(root)?;
    let state = BuildState::load(root)?;
    if state
        .knowledge_mirror
        .as_ref()
        .is_some_and(|mirror| mirror.fingerprint == fingerprint)
        && mirror_layout_complete(root)
    {
        return Ok(());
    }

    write_unified_knowledge_mirror(root, rows, corpus).await?;

    let mut next_state = state;
    next_state.knowledge_mirror = Some(KnowledgeMirrorState {
        fingerprint,
        generated_at_unix_nanos: Utc::now().timestamp_nanos_opt().unwrap_or_default(),
    });
    next_state.save(root)?;
    Ok(())
}

pub(crate) async fn register_unified_knowledge_mirror(
    context: &SessionContext,
    root: &Path,
) -> Result<()> {
    for table in unified_table_names() {
        let path = mirror_table_dir(root, table);
        if !path.exists() {
            return Err(TemboError::InvalidVaultOperation(format!(
                "knowledge mirror table missing: {}",
                path.display()
            )));
        }
        context
            .register_parquet(
                table,
                path.to_string_lossy().as_ref(),
                ParquetReadOptions::default(),
            )
            .await?;
    }
    Ok(())
}

async fn write_unified_knowledge_mirror(
    root: &Path,
    rows: &UnifiedKnowledgeRows,
    corpus: &DialogueCorpus,
) -> Result<()> {
    let tmp_root = root.join(TMP_DIR);
    let mirror_root = root.join(MIRROR_DIR);
    fs::create_dir_all(&tmp_root)?;
    let stage_root = tmp_root.join(format!(
        "stage-{}",
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    fs::create_dir_all(&stage_root)?;

    let context = SessionContext::new();
    context.register_batch("documents_seed", documents_batch(&rows.documents)?)?;
    context.register_batch(
        "document_entities_seed",
        document_entities_batch(&rows.document_entities)?,
    )?;
    context.register_batch(
        "document_events_seed",
        document_events_batch(&rows.document_events)?,
    )?;
    context.register_batch(
        "document_time_spans_seed",
        document_time_spans_batch(&rows.document_time_spans)?,
    )?;
    context.register_batch(
        "document_tags_seed",
        document_tags_batch(&rows.document_tags)?,
    )?;
    context.register_batch(
        "document_sources_seed",
        document_sources_batch(&rows.document_sources)?,
    )?;
    context.register_batch("dialogues_seed", dialogues_batch(&corpus.dialogues)?)?;
    context.register_batch("sessions_seed", sessions_batch(&corpus.sessions)?)?;
    context.register_batch("messages_seed", messages_batch(&corpus.messages)?)?;
    context.register_batch(
        "message_components_seed",
        message_components_batch(&corpus.message_components)?,
    )?;
    context.register_batch("entities_seed", entities_batch(&corpus.entities)?)?;
    context.register_batch("aliases_seed", aliases_batch(&corpus.aliases)?)?;
    context.register_batch("events_seed", events_batch(&corpus.events)?)?;
    context.register_batch(
        "participants_seed",
        participants_batch(&corpus.participants)?,
    )?;
    context.register_batch("time_spans_seed", time_spans_batch(&corpus.time_spans)?)?;
    context.register_batch(
        "source_support_seed",
        source_support_batch(&corpus.source_support)?,
    )?;
    context.register_batch(
        "benchmark_questions_seed",
        benchmark_questions_batch(&corpus.benchmark_questions)?,
    )?;
    context.register_batch(
        "benchmark_evidence_seed",
        benchmark_evidence_batch(&corpus.benchmark_evidence)?,
    )?;

    write_seed_table(&context, "documents_seed", &stage_root.join("documents")).await?;
    write_seed_table(
        &context,
        "document_entities_seed",
        &stage_root.join("document_entities"),
    )
    .await?;
    write_seed_table(
        &context,
        "document_events_seed",
        &stage_root.join("document_events"),
    )
    .await?;
    write_seed_table(
        &context,
        "document_time_spans_seed",
        &stage_root.join("document_time_spans"),
    )
    .await?;
    write_seed_table(
        &context,
        "document_tags_seed",
        &stage_root.join("document_tags"),
    )
    .await?;
    write_seed_table(
        &context,
        "document_sources_seed",
        &stage_root.join("document_sources"),
    )
    .await?;
    write_seed_table(&context, "dialogues_seed", &stage_root.join("dialogues")).await?;
    write_seed_table(&context, "sessions_seed", &stage_root.join("sessions")).await?;
    write_seed_table(&context, "messages_seed", &stage_root.join("messages")).await?;
    write_seed_table(
        &context,
        "message_components_seed",
        &stage_root.join("message_components"),
    )
    .await?;
    write_seed_table(&context, "entities_seed", &stage_root.join("entities")).await?;
    write_seed_table(&context, "aliases_seed", &stage_root.join("aliases")).await?;
    write_seed_table(&context, "events_seed", &stage_root.join("events")).await?;
    write_seed_table(
        &context,
        "participants_seed",
        &stage_root.join("participants"),
    )
    .await?;
    write_seed_table(&context, "time_spans_seed", &stage_root.join("time_spans")).await?;
    write_seed_table(
        &context,
        "source_support_seed",
        &stage_root.join("source_support"),
    )
    .await?;
    write_seed_table(
        &context,
        "benchmark_questions_seed",
        &stage_root.join("benchmark_questions"),
    )
    .await?;
    write_seed_table(
        &context,
        "benchmark_evidence_seed",
        &stage_root.join("benchmark_evidence"),
    )
    .await?;

    if mirror_root.exists() {
        fs::remove_dir_all(&mirror_root)?;
    }
    fs::rename(&stage_root, &mirror_root)?;
    if tmp_root.exists() && tmp_root.read_dir()?.next().is_none() {
        fs::remove_dir_all(&tmp_root)?;
    }
    Ok(())
}

async fn write_seed_table(context: &SessionContext, seed_name: &str, target: &Path) -> Result<()> {
    if target.exists() {
        fs::remove_dir_all(target)?;
    }
    context
        .table(seed_name)
        .await?
        .write_parquet(
            target.to_string_lossy().as_ref(),
            DataFrameWriteOptions::new(),
            None,
        )
        .await?;
    Ok(())
}

fn unified_knowledge_fingerprint(index: &VaultIndex) -> String {
    let mut hasher = blake3::Hasher::new();
    for node in index.nodes.iter().filter(|node| node.content_raw.is_some()) {
        hasher.update(node.path.as_bytes());
        hasher.update(b"\0");
        hasher.update(node.content_hash.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().to_hex().to_string()
}

fn mirror_layout_complete(root: &Path) -> bool {
    unified_table_names()
        .iter()
        .all(|table| mirror_table_dir(root, table).is_dir())
}

fn mirror_table_dir(root: &Path, table: &str) -> PathBuf {
    root.join(MIRROR_DIR).join(table)
}

fn unified_table_names() -> [&'static str; 18] {
    [
        "documents",
        "document_entities",
        "document_events",
        "document_time_spans",
        "document_tags",
        "document_sources",
        "dialogues",
        "sessions",
        "messages",
        "message_components",
        "entities",
        "aliases",
        "events",
        "participants",
        "time_spans",
        "source_support",
        "benchmark_questions",
        "benchmark_evidence",
    ]
}

struct MirrorLock {
    path: PathBuf,
}

impl Drop for MirrorLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn acquire_mirror_lock(root: &Path) -> Result<MirrorLock> {
    let path = root.join(LOCK_FILE);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    for _ in 0..LOCK_RETRY_LIMIT {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(MirrorLock { path }),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                thread::sleep(Duration::from_millis(LOCK_RETRY_DELAY_MS));
            }
            Err(error) => return Err(error.into()),
        }
    }

    Err(TemboError::InvalidVaultOperation(format!(
        "timed out waiting for mirror lock {}",
        path.display()
    )))
}
