mod arrow;
mod build_state;
mod config;
mod diagnostics;
mod domain;
mod error;
mod frontmatter;
mod ingest;
mod knowledge;
mod markdown;
mod mime;
mod query;
mod renderer;
mod resolver;
mod scanner;
mod table_provider;
mod update;

pub use config::{
    DocTypeConfig, KnowledgeConfig, KnowledgeTypeConfig, RenderStylesConfig, RenderTheme,
    TemboConfig, TemboConfigOverrides, load_tembo_config,
};
pub use diagnostics::{BuildDiagnostic, DiagnosticKind, DiagnosticSeverity};
pub use domain::{AssetRow, EdgeRow, EntityType, IncrementalScanStats, NodeRow, VaultIndex};
pub use error::{Result, TemboError};
pub use ingest::{IngestAppendRequest, IngestResult, RetrievalContext, ingest_turn};
pub use query::{ExternalDataset, ExternalDatasetFormat, QueryEngine, QueryResultSet};
pub use renderer::{
    IncrementalRenderStats, RenderedPage, RenderedSite, render_site, render_site_from_index,
};
pub use update::{
    AgentProposalConflictDraft, AgentProposalDraft, AppendSessionMessageRequest, DocumentWrite,
    UpdateOperationKind, UpdateResult, append_session_message, submit_agent_proposal,
};

use std::path::Path;

pub fn build_index(root: &Path, config: &TemboConfig) -> Result<VaultIndex> {
    scanner::scan_vault(root, config)
}

pub async fn build_query_engine(root: &Path, config: &TemboConfig) -> Result<QueryEngine> {
    build_query_engine_with_datasets(root, config, &[]).await
}

pub async fn build_query_engine_with_datasets(
    root: &Path,
    config: &TemboConfig,
    datasets: &[ExternalDataset],
) -> Result<QueryEngine> {
    let index = build_index(root, config)?;
    QueryEngine::try_from_index(root, index, datasets).await
}
