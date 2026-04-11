use crate::config::TemboConfig;
use crate::diagnostics::BuildDiagnostic;
use crate::domain::{AssetRow, EntityType, ParsedFile};
use crate::error::Result;
use crate::{frontmatter, markdown};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(crate) fn parse_markdown_file(
    absolute_path: &Path,
    relative_path: String,
    mime_type: String,
    default_entity_type: EntityType,
    diagnostics: &mut Vec<BuildDiagnostic>,
) -> Result<ParsedFile> {
    let raw_bytes = fs::read(absolute_path)?;
    let content_hash = blake3::hash(&raw_bytes).to_hex().to_string();
    let raw_text = String::from_utf8_lossy(&raw_bytes).into_owned();
    let stem = absolute_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("untitled")
        .to_string();

    let (frontmatter, body) = match frontmatter::parse_markdown_frontmatter(&raw_text) {
        Ok(result) => result,
        Err(error) => {
            diagnostics.push(BuildDiagnostic::invalid_frontmatter(
                relative_path.clone(),
                error.to_string(),
            ));
            (frontmatter::FrontmatterData::default(), raw_text.as_str())
        }
    };

    Ok(ParsedFile {
        relative_path,
        title: frontmatter.title.unwrap_or(stem),
        mime_type,
        entity_type: frontmatter.entity_type.unwrap_or(default_entity_type),
        content_hash,
        tags: frontmatter.tags,
        aliases: frontmatter.aliases,
        date_days_since_epoch: frontmatter.date_days_since_epoch,
        metadata: frontmatter.metadata,
        references: markdown::extract_all_links(body),
        content_raw: Some(body.to_string()),
        asset: None,
    })
}

pub(crate) fn parse_image_file(
    absolute_path: &Path,
    relative_path: String,
    mime_type: String,
    entity_type: EntityType,
) -> Result<ParsedFile> {
    let bytes = fs::read(absolute_path)?;
    let content_hash = blake3::hash(&bytes).to_hex().to_string();
    let asset = deferred_asset_row(relative_path.clone(), mime_type.clone(), bytes.len() as i64);

    Ok(ParsedFile {
        relative_path: relative_path.clone(),
        title: file_title(absolute_path),
        mime_type,
        entity_type,
        content_hash,
        tags: Vec::new(),
        aliases: Vec::new(),
        date_days_since_epoch: None,
        metadata: BTreeMap::new(),
        references: Vec::new(),
        content_raw: None,
        asset: Some(asset),
    })
}

pub(crate) fn parse_pdf_file(
    absolute_path: &Path,
    relative_path: String,
    mime_type: String,
    entity_type: EntityType,
    config: &TemboConfig,
) -> Result<ParsedFile> {
    let bytes = fs::read(absolute_path)?;
    let content_hash = blake3::hash(&bytes).to_hex().to_string();
    let _ = config;
    let asset = deferred_asset_row(relative_path.clone(), mime_type.clone(), bytes.len() as i64);

    Ok(ParsedFile {
        relative_path: relative_path.clone(),
        title: file_title(absolute_path),
        mime_type,
        entity_type,
        content_hash,
        tags: Vec::new(),
        aliases: Vec::new(),
        date_days_since_epoch: None,
        metadata: BTreeMap::new(),
        references: Vec::new(),
        content_raw: None,
        asset: Some(asset),
    })
}

fn file_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("untitled")
        .to_string()
}

fn deferred_asset_row(path: String, mime_type: String, file_size_bytes: i64) -> AssetRow {
    AssetRow {
        path,
        mime_type,
        file_size_bytes,
        img_width: None,
        img_height: None,
        pdf_page_count: None,
        pdf_title: None,
        exif_created: None,
    }
}
