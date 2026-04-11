use crate::{
    DiagnosticKind, ExternalDataset, ExternalDatasetFormat, TemboConfig, build_query_engine,
    build_query_engine_with_datasets,
};
use datafusion::arrow::array::StringArray;
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::dataframe::DataFrameWriteOptions;
use datafusion::prelude::SessionContext;
use std::fs;
use std::sync::Arc;
use tempfile::tempdir;

#[tokio::test]
async fn query_engine_executes_sql() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("alpha.md"),
        "---\ntags: [rust]\n---\n[[Beta]]",
    )
    .expect("write alpha");
    fs::write(temp.path().join("beta.md"), "# Beta").expect("write beta");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let result = engine
        .query("SELECT path, title FROM nodes ORDER BY path")
        .await
        .expect("query");

    assert_eq!(result.batches.len(), 1);
    assert!(result.pretty.contains("alpha.md"));
    assert!(result.pretty.contains("beta.md"));
}

#[tokio::test]
async fn query_engine_registers_backlinks_view() {
    let temp = tempdir().expect("tempdir");
    fs::write(temp.path().join("alpha.md"), "[[Beta]]").expect("write alpha");
    fs::write(temp.path().join("beta.md"), "# Beta").expect("write beta");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let result = engine
        .query("SELECT target_path, source_path FROM backlinks ORDER BY source_path")
        .await
        .expect("query");

    assert!(result.pretty.contains("beta.md"));
    assert!(result.pretty.contains("alpha.md"));
}

#[tokio::test]
async fn query_engine_registers_documents_projection() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("raw")).expect("raw dir");
    fs::write(
        temp.path().join("raw/overview.md"),
        "---\ntitle: Overview\n---\nTembo overview",
    )
    .expect("write page");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let result = engine
        .query("SELECT path, doc_type, source_layer FROM documents")
        .await
        .expect("query");

    assert!(result.pretty.contains("raw/overview.md"));
    assert!(result.pretty.contains("raw_note"));
    assert!(result.pretty.contains("raw"));
}

#[tokio::test]
async fn query_engine_registers_introspection_tables() {
    let temp = tempdir().expect("tempdir");
    fs::write(temp.path().join("index.md"), "# Home").expect("write page");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let tables = engine
        .query("SELECT table_name FROM tembo_tables WHERE table_name IN ('documents', 'tembo_tables') ORDER BY table_name")
        .await
        .expect("tables");
    let columns = engine
        .query("SELECT column_name FROM tembo_columns WHERE object_name = 'documents' ORDER BY ordinal_position")
        .await
        .expect("columns");
    let views = engine
        .query("SELECT view_name FROM tembo_views WHERE view_name = 'all_docs'")
        .await
        .expect("views");

    assert!(tables.pretty.contains("documents"));
    assert!(tables.pretty.contains("tembo_tables"));
    assert!(columns.pretty.contains("document_id"));
    assert!(columns.pretty.contains("knowledge_type"));
    assert!(views.pretty.contains("all_docs"));
}

#[tokio::test]
async fn query_engine_preserves_frontmatter_defined_page_taxonomy() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join(".tembo")).expect("config dir");
    fs::write(
        temp.path().join(".tembo/config.toml"),
        "[knowledge]\ndefault_knowledge_type = \"wiki\"\n[knowledge.doc_types.research_note]\nknowledge_type = \"lab-memory\"\n",
    )
    .expect("write config");
    fs::create_dir_all(temp.path().join("wiki/concepts")).expect("wiki dir");
    fs::write(
        temp.path().join("wiki/concepts/lsm.md"),
        "---\ntitle: LSM Trees\ndoc_type: research_note\nknowledge_type: lab-memory\n---\nLSM trees power storage engines.",
    )
    .expect("write page");

    let config = crate::load_tembo_config(temp.path()).expect("load config");
    let engine = build_query_engine(temp.path(), &config)
        .await
        .expect("engine");
    let result = engine
        .query("SELECT path, doc_type, knowledge_type FROM documents")
        .await
        .expect("query");

    assert!(result.pretty.contains("wiki/concepts/lsm.md"));
    assert!(result.pretty.contains("research_note"));
    assert!(result.pretty.contains("lab-memory"));
}

#[tokio::test]
async fn query_engine_registers_unified_document_views() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("wiki/concepts")).expect("wiki dir");
    fs::create_dir_all(temp.path().join("sessions/demo/messages")).expect("session dir");
    fs::write(
        temp.path().join("wiki/concepts/lsm.md"),
        "---\ntitle: LSM Trees\ndoc_type: concept\nknowledge_type: wiki\nentities: [LSM-Tree]\nevents: [storage summit]\ntimestamp: 2026-04-10\nsummary: Core storage-engine note.\n---\nLSM trees power storage engines.",
    )
    .expect("write wiki doc");
    fs::write(
        temp.path().join("sessions/demo/index.md"),
        "---\ntitle: Demo Session\ndoc_type: session\nknowledge_type: memory\nsession_id: demo\nsession_index: 1\nstarted_at: 2026-04-11T10:00:00Z\n---\nSession summary",
    )
    .expect("write session index");
    fs::write(
        temp.path().join("sessions/demo/messages/001.md"),
        "---\ntitle: Message 001\ndoc_type: session_message\nknowledge_type: memory\nsession_id: demo\nmessage_id: 001\nturn_index: 1\nspeaker: Alice\nrole: user\ntimestamp: 2026-04-11T10:00:00Z\nentities: [LSM Tree]\nevents: [board dinner]\ncomponent_type: fact\n---\nAlice connected LSM Tree ideas to the board dinner discussion.",
    )
    .expect("write message");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");

    let all_docs_count = engine
        .query("SELECT COUNT(*) AS count FROM all_docs")
        .await
        .expect("all docs count");
    let documents_count = engine
        .query("SELECT COUNT(*) AS count FROM documents")
        .await
        .expect("documents count");
    let enriched = engine
        .query(
            "SELECT path, doc_type, knowledge_type, entity, event \
             FROM all_docs_enriched \
             WHERE entity IN ('LSM-Tree', 'LSM Tree') \
             ORDER BY path",
        )
        .await
        .expect("enriched");
    let entities = engine
        .query(
            "SELECT path, entity_name, canonical_entity_id \
             FROM all_doc_entities \
             ORDER BY path, entity_name",
        )
        .await
        .expect("entities");

    assert_eq!(all_docs_count.pretty, documents_count.pretty);
    assert!(enriched.pretty.contains("wiki/concepts/lsm.md"));
    assert!(enriched.pretty.contains("sessions/demo/messages/001.md"));
    assert!(enriched.pretty.contains("concept"));
    assert!(enriched.pretty.contains("memory"));
    assert!(entities.pretty.contains("LSM-Tree"));
    assert!(entities.pretty.contains("lsm-tree"));
}

#[tokio::test]
async fn query_engine_creates_unified_knowledge_mirror() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("wiki/concepts")).expect("wiki dir");
    fs::create_dir_all(temp.path().join("sessions/demo/messages")).expect("session dir");
    fs::write(
        temp.path().join("wiki/concepts/lsm.md"),
        "---\ntitle: LSM Trees\ndoc_type: concept\nknowledge_type: wiki\nentities: [LSM-Tree]\n---\nLSM trees power storage engines.",
    )
    .expect("write wiki doc");
    fs::write(
        temp.path().join("sessions/demo/index.md"),
        "---\ntitle: Demo Session\ndoc_type: session\nknowledge_type: memory\nsession_id: demo\nsession_index: 1\n---\nSession summary",
    )
    .expect("write session");
    fs::write(
        temp.path().join("sessions/demo/messages/001.md"),
        "---\ntitle: Message 001\ndoc_type: session_message\nknowledge_type: memory\nsession_id: demo\nmessage_id: 001\nturn_index: 1\nspeaker: Alice\nrole: user\nentities: [LSM-Tree]\ncomponent_type: fact\n---\nAlice mentioned LSM-Tree.",
    )
    .expect("write message");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let result = engine
        .query("SELECT path FROM documents ORDER BY path")
        .await
        .expect("query");

    assert!(result.pretty.contains("wiki/concepts/lsm.md"));
    assert!(temp.path().join(".tembo/mirror/documents").is_dir());
    assert!(temp.path().join(".tembo/mirror/document_entities").is_dir());
    assert!(temp.path().join(".tembo/mirror/messages").is_dir());
    assert!(
        temp.path()
            .join(".tembo/mirror/message_components")
            .is_dir()
    );
}

#[tokio::test]
async fn query_engine_rebuilds_missing_or_stale_mirror_without_ghost_documents() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("wiki/concepts")).expect("wiki dir");
    fs::write(
        temp.path().join("wiki/concepts/alpha.md"),
        "---\ntitle: Alpha\ndoc_type: concept\nknowledge_type: wiki\nentities: [Alpha]\n---\nAlpha doc.",
    )
    .expect("write alpha");

    let first = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("first engine");
    let first_docs = first
        .query("SELECT path FROM documents ORDER BY path")
        .await
        .expect("first docs");
    assert!(first_docs.pretty.contains("wiki/concepts/alpha.md"));

    fs::remove_dir_all(temp.path().join(".tembo/mirror")).expect("remove mirror");
    fs::remove_file(temp.path().join("wiki/concepts/alpha.md")).expect("remove alpha");
    fs::write(
        temp.path().join("wiki/concepts/beta.md"),
        "---\ntitle: Beta\ndoc_type: concept\nknowledge_type: wiki\nentities: [Beta]\n---\nBeta doc.",
    )
    .expect("write beta");

    let second = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("second engine");
    let second_docs = second
        .query("SELECT path FROM documents ORDER BY path")
        .await
        .expect("second docs");

    assert!(!second_docs.pretty.contains("wiki/concepts/alpha.md"));
    assert!(second_docs.pretty.contains("wiki/concepts/beta.md"));
    assert!(temp.path().join(".tembo/mirror/documents").is_dir());
}

#[tokio::test]
async fn query_engine_supports_filtered_projected_queries() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("alpha.md"),
        "---\ntype: model\ntitle: Alpha\nversion: 1.0.0\n---\nAlpha note",
    )
    .expect("write alpha");
    fs::write(
        temp.path().join("beta.md"),
        "---\ntitle: Beta\n---\nBeta note",
    )
    .expect("write beta");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let result = engine
        .query(
            "SELECT path \
             FROM nodes \
             WHERE entity_type = 'Model' \
             ORDER BY path \
             LIMIT 1",
        )
        .await
        .expect("query");

    assert!(result.pretty.contains("alpha.md"));
    assert!(!result.pretty.contains("beta.md"));
}

#[tokio::test]
async fn query_engine_emits_orphaned_asset_diagnostic() {
    let temp = tempdir().expect("tempdir");
    fs::write(temp.path().join("alpha.md"), "# Alpha").expect("write alpha");
    fs::write(temp.path().join("unused.png"), b"not-a-real-png").expect("write asset");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");

    assert!(engine.index.diagnostics.iter().any(|diagnostic| {
        diagnostic.kind == DiagnosticKind::OrphanedAsset && diagnostic.source_path == "unused.png"
    }));
}

#[tokio::test]
async fn query_engine_emits_broken_entity_diagnostic_for_model_without_version() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("model.md"),
        "---\ntype: model\ntitle: Engine\nowner: docs\n---\n# Engine",
    )
    .expect("write model");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");

    assert!(engine.index.diagnostics.iter().any(|diagnostic| {
        diagnostic.kind == DiagnosticKind::BrokenEntity && diagnostic.source_path == "model.md"
    }));
}

#[tokio::test]
async fn query_engine_allows_model_with_version_metadata() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("model.md"),
        "---\ntype: model\ntitle: Engine\nversion: 1.0.0\n---\n# Engine",
    )
    .expect("write model");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");

    assert!(!engine.index.diagnostics.iter().any(|diagnostic| {
        diagnostic.kind == DiagnosticKind::BrokenEntity && diagnostic.source_path == "model.md"
    }));
}

#[tokio::test]
async fn query_engine_joins_notes_with_external_csv() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("alpha.md"),
        "---\ntitle: Alpha\n---\nAlpha note",
    )
    .expect("write alpha");
    fs::write(
        temp.path().join("beta.md"),
        "---\ntitle: Beta\n---\nBeta note",
    )
    .expect("write beta");
    fs::write(
        temp.path().join("people.csv"),
        "note_title,team\nAlpha,Docs\nBeta,Platform\n",
    )
    .expect("write csv");

    let datasets = vec![ExternalDataset::new(
        "people",
        temp.path().join("people.csv").to_string_lossy().to_string(),
        ExternalDatasetFormat::Csv,
    )];

    let engine = build_query_engine_with_datasets(temp.path(), &TemboConfig::default(), &datasets)
        .await
        .expect("engine");
    let result = engine
        .query(
            "SELECT n.path, p.team \
             FROM nodes n \
             JOIN people p ON n.title = p.note_title \
             ORDER BY n.path",
        )
        .await
        .expect("query");

    assert!(result.pretty.contains("alpha.md"));
    assert!(result.pretty.contains("Docs"));
    assert!(result.pretty.contains("beta.md"));
    assert!(result.pretty.contains("Platform"));
}

#[tokio::test]
async fn query_engine_registers_external_json() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("alpha.md"),
        "---\ntitle: Alpha\n---\nAlpha note",
    )
    .expect("write alpha");
    fs::write(
        temp.path().join("people.json"),
        "{\"note_title\":\"Alpha\",\"team\":\"Docs\"}\n",
    )
    .expect("write json");

    let datasets = vec![ExternalDataset::new(
        "people_json",
        temp.path()
            .join("people.json")
            .to_string_lossy()
            .to_string(),
        ExternalDatasetFormat::Json,
    )];

    let engine = build_query_engine_with_datasets(temp.path(), &TemboConfig::default(), &datasets)
        .await
        .expect("engine");
    let result = engine
        .query(
            "SELECT n.path, p.team \
             FROM nodes n \
             JOIN people_json p ON n.title = p.note_title",
        )
        .await
        .expect("query");

    assert!(result.pretty.contains("alpha.md"));
    assert!(result.pretty.contains("Docs"));
}

#[tokio::test]
async fn query_engine_registers_memory_tables_and_views() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("sessions/demo/messages")).expect("session dirs");
    fs::write(temp.path().join("index.md"), "# Home").expect("write note");
    fs::write(
        temp.path().join("sessions/demo/index.md"),
        "---\ntitle: Demo Session\nsession_id: demo\nsession_index: 1\nstarted_at: 2026-04-11T10:00:00Z\n---\nBoard dinner discussion",
    )
    .expect("write session index");
    fs::write(
        temp.path().join("sessions/demo/messages/001.md"),
        "---\nsession_id: demo\nmessage_id: 001\nturn_index: 1\nspeaker: Caroline\nrole: user\nentities: [Caroline]\nevent: board dinner\ncomponent_type: fact\n---\nCaroline attended the board dinner in March.",
    )
    .expect("write message");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");

    let dialogues = engine
        .query("SELECT COUNT(*) AS count FROM dialogues")
        .await
        .expect("dialogues");
    let components = engine
        .query(
            "SELECT component_type, speaker \
             FROM component_evidence \
             WHERE raw_message_id = '001' AND dialogue_id = 'demo'",
        )
        .await
        .expect("components");
    let sessions = engine
        .query(
            "SELECT session_id, message_count \
             FROM sessions \
             WHERE session_id = 'demo'",
        )
        .await
        .expect("sessions");
    let messages = engine
        .query(
            "SELECT speaker, text \
             FROM messages \
             WHERE session_id = 'demo'",
        )
        .await
        .expect("messages");

    assert!(dialogues.pretty.contains("1"));
    assert!(components.pretty.contains("fact"));
    assert!(components.pretty.contains("Caroline"));
    assert!(sessions.pretty.contains("demo"));
    assert!(messages.pretty.contains("board dinner"));
}

#[tokio::test]
async fn query_engine_registers_external_parquet() {
    let temp = tempdir().expect("tempdir");
    fs::write(
        temp.path().join("alpha.md"),
        "---\ntitle: Alpha\n---\nAlpha note",
    )
    .expect("write alpha");

    let parquet_dir = temp.path().join("people.parquet");
    let ctx = SessionContext::new();
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("note_title", DataType::Utf8, false),
            Field::new("team", DataType::Utf8, false),
        ])),
        vec![
            Arc::new(StringArray::from(vec!["Alpha"])),
            Arc::new(StringArray::from(vec!["Docs"])),
        ],
    )
    .expect("batch");
    ctx.register_batch("people_seed", batch)
        .expect("register batch");
    ctx.table("people_seed")
        .await
        .expect("table")
        .write_parquet(
            parquet_dir.to_string_lossy().as_ref(),
            DataFrameWriteOptions::new(),
            None,
        )
        .await
        .expect("write parquet");

    let datasets = vec![ExternalDataset::new(
        "people_parquet",
        parquet_dir.to_string_lossy().to_string(),
        ExternalDatasetFormat::Parquet,
    )];

    let engine = build_query_engine_with_datasets(temp.path(), &TemboConfig::default(), &datasets)
        .await
        .expect("engine");
    let result = engine
        .query(
            "SELECT n.path, p.team \
             FROM nodes n \
             JOIN people_parquet p ON n.title = p.note_title",
        )
        .await
        .expect("query");

    assert!(result.pretty.contains("alpha.md"));
    assert!(result.pretty.contains("Docs"));
}

#[tokio::test]
async fn query_engine_without_session_keeps_session_tables_empty() {
    let temp = tempdir().expect("tempdir");
    fs::write(temp.path().join("index.md"), "# Home").expect("write note");

    let engine = build_query_engine(temp.path(), &TemboConfig::default())
        .await
        .expect("engine");
    let result = engine
        .query("SELECT COUNT(*) AS count FROM dialogues")
        .await
        .expect("query");

    assert!(result.pretty.contains("0"));
}
