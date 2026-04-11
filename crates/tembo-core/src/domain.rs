use crate::diagnostics::BuildDiagnostic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntityType {
    Note,
    Entity,
    Model,
    Asset,
}

impl EntityType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Entity => "Entity",
            Self::Model => "Model",
            Self::Asset => "Asset",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct IncrementalScanStats {
    pub added: usize,
    pub changed: usize,
    pub unchanged: usize,
    pub deleted: usize,
    pub reused: usize,
}

#[derive(Debug, Clone)]
pub struct NodeRow {
    pub path: String,
    pub title: String,
    pub mime_type: String,
    pub entity_type: EntityType,
    pub content_hash: String,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub date_days_since_epoch: Option<i32>,
    pub metadata: BTreeMap<String, String>,
    pub references: Vec<(String, Option<String>)>,
    pub content_raw: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeRow {
    pub source_path: String,
    pub target_path: Option<String>,
    pub raw_target: String,
    pub context: Option<String>,
    pub link_type: String,
    pub is_broken: bool,
    pub ambiguous: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssetRow {
    pub path: String,
    pub mime_type: String,
    pub file_size_bytes: i64,
    pub img_width: Option<i32>,
    pub img_height: Option<i32>,
    pub pdf_page_count: Option<i32>,
    pub pdf_title: Option<String>,
    pub exif_created: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ParsedFile {
    pub relative_path: String,
    pub title: String,
    pub mime_type: String,
    pub entity_type: EntityType,
    pub content_hash: String,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub date_days_since_epoch: Option<i32>,
    pub metadata: BTreeMap<String, String>,
    pub references: Vec<(String, Option<String>)>,
    pub content_raw: Option<String>,
    pub asset: Option<AssetRow>,
}

#[derive(Debug, Clone)]
pub struct VaultIndex {
    pub nodes: Vec<NodeRow>,
    pub edges: Vec<EdgeRow>,
    pub assets: Vec<AssetRow>,
    pub diagnostics: Vec<BuildDiagnostic>,
    pub scan_stats: IncrementalScanStats,
}
