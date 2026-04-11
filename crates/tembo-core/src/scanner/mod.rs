mod parse;
mod paths;

use crate::build_state::{BuildState, SourceStateEntry, compute_scan_state_delta};
use crate::config::TemboConfig;
use crate::diagnostics::BuildDiagnostic;
use crate::domain::{IncrementalScanStats, NodeRow, ParsedFile, VaultIndex};
use crate::error::{Result, TemboError};
use crate::{mime, resolver};
use ignore::WalkBuilder;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(crate) fn scan_vault(root: &Path, config: &TemboConfig) -> Result<VaultIndex> {
    let mut build_state = BuildState::load(root)?;
    let mut parsed_files = Vec::new();
    let mut diagnostics = Vec::new();
    let mut next_sources = BTreeMap::new();
    let mut scan_stats = IncrementalScanStats::default();

    for entry in WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .build()
    {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => return Err(TemboError::Io(std::io::Error::other(error))),
        };

        if !entry
            .file_type()
            .map(|file_type| file_type.is_file())
            .unwrap_or(false)
        {
            continue;
        }

        let absolute_path = entry.into_path();
        let relative_path = paths::relative_path(root, &absolute_path)?;
        if paths::is_ignored_infrastructure_path(&relative_path) {
            continue;
        }
        let (file_kind, mime_type, default_entity_type) = mime::classify(&relative_path);

        match file_kind {
            mime::FileKind::Unsupported => {
                diagnostics.push(BuildDiagnostic::unsupported_file(relative_path));
            }
            mime::FileKind::Markdown | mime::FileKind::Image | mime::FileKind::Pdf => {
                let metadata = fs::metadata(&absolute_path)?;
                if let Some(cached) = build_state.sources.get(&relative_path)
                    && cached.metadata_matches(&metadata)
                {
                    scan_stats.unchanged += 1;
                    scan_stats.reused += 1;
                    diagnostics.extend(cached.diagnostics.clone());
                    parsed_files.push(cached.parsed.clone());
                    next_sources.insert(relative_path, cached.clone());
                    continue;
                }

                let mut file_diagnostics = Vec::new();
                let parsed = parse_supported_file(
                    file_kind,
                    &absolute_path,
                    relative_path.clone(),
                    mime_type,
                    default_entity_type,
                    config,
                    &mut file_diagnostics,
                )?;
                let next_entry = SourceStateEntry::from_parts(
                    &metadata,
                    parsed.clone(),
                    file_diagnostics.clone(),
                );
                diagnostics.extend(file_diagnostics);
                parsed_files.push(parsed);
                next_sources.insert(relative_path, next_entry);
            }
        }
    }

    let delta = compute_scan_state_delta(&build_state.sources, &next_sources)?;
    scan_stats.added = delta.added;
    scan_stats.changed = delta.changed;
    scan_stats.unchanged = delta.unchanged;
    scan_stats.deleted = delta.deleted;
    build_state.sources = next_sources;
    build_state.save(root)?;

    let nodes: Vec<NodeRow> = parsed_files
        .iter()
        .map(|parsed| NodeRow {
            path: parsed.relative_path.clone(),
            title: parsed.title.clone(),
            mime_type: parsed.mime_type.clone(),
            entity_type: parsed.entity_type,
            content_hash: parsed.content_hash.clone(),
            tags: parsed.tags.clone(),
            aliases: parsed.aliases.clone(),
            date_days_since_epoch: parsed.date_days_since_epoch,
            metadata: parsed.metadata.clone(),
            references: parsed.references.clone(),
            content_raw: parsed.content_raw.clone(),
        })
        .collect();

    let assets = parsed_files
        .into_iter()
        .filter_map(|parsed| parsed.asset)
        .collect::<Vec<_>>();

    let (edges, mut edge_diagnostics) = resolver::build_edges(&nodes);
    diagnostics.append(&mut edge_diagnostics);

    Ok(VaultIndex {
        nodes,
        edges,
        assets,
        diagnostics,
        scan_stats,
    })
}

fn parse_supported_file(
    file_kind: mime::FileKind,
    absolute_path: &Path,
    relative_path: String,
    mime_type: String,
    default_entity_type: crate::domain::EntityType,
    config: &TemboConfig,
    diagnostics: &mut Vec<BuildDiagnostic>,
) -> Result<ParsedFile> {
    match file_kind {
        mime::FileKind::Markdown => parse::parse_markdown_file(
            absolute_path,
            relative_path,
            mime_type,
            default_entity_type,
            diagnostics,
        ),
        mime::FileKind::Image => {
            parse::parse_image_file(absolute_path, relative_path, mime_type, default_entity_type)
        }
        mime::FileKind::Pdf => parse::parse_pdf_file(
            absolute_path,
            relative_path,
            mime_type,
            default_entity_type,
            config,
        ),
        mime::FileKind::Unsupported => unreachable!("unsupported files should not be parsed"),
    }
}

#[cfg(test)]
mod tests {
    use super::scan_vault;
    use crate::config::TemboConfig;
    use std::fs;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn scans_markdown_and_resolves_links() {
        let temp = tempdir().expect("tempdir");
        fs::write(
            temp.path().join("alpha.md"),
            "---\ntitle: Alpha\naliases: [A]\n---\nlinks [[Beta]] [[Missing]]",
        )
        .expect("write alpha");
        fs::write(temp.path().join("beta.md"), "# Beta").expect("write beta");

        let index = scan_vault(temp.path(), &TemboConfig::default()).expect("scan vault");

        assert_eq!(index.nodes.len(), 2);
        assert_eq!(index.edges.len(), 2);
        assert_eq!(index.edges[0].target_path.as_deref(), Some("beta.md"));
        assert!(index.edges[1].is_broken);
        assert_eq!(index.diagnostics.len(), 1);
        assert_eq!(index.scan_stats.added, 2);
    }

    #[test]
    fn ignores_tembo_managed_files_and_generated_output() {
        let temp = tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join(".tembo/site")).expect("create tembo dirs");
        fs::write(temp.path().join("index.md"), "# Home").expect("write note");
        fs::write(
            temp.path().join(".tembo/site-overrides.css"),
            "a { color: red; }",
        )
        .expect("write css");
        fs::write(temp.path().join(".tembo/config.toml"), "strict = false").expect("write config");
        fs::write(temp.path().join(".tembo/site/index.html"), "<h1>built</h1>")
            .expect("write built page");

        let index = scan_vault(temp.path(), &TemboConfig::default()).expect("scan vault");

        assert_eq!(index.nodes.len(), 1);
        assert_eq!(index.nodes[0].path, "index.md");
        assert!(index.diagnostics.is_empty());
    }

    #[test]
    fn ignores_git_infrastructure_files() {
        let temp = tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join(".git")).expect("create git dir");
        fs::write(temp.path().join("index.md"), "# Home").expect("write note");
        fs::write(temp.path().join(".git/description"), "repo metadata").expect("write git file");

        let index = scan_vault(temp.path(), &TemboConfig::default()).expect("scan vault");

        assert_eq!(index.nodes.len(), 1);
        assert_eq!(index.nodes[0].path, "index.md");
        assert!(index.diagnostics.is_empty());
    }

    #[test]
    fn reuses_cached_parse_results_for_unchanged_files() {
        let temp = tempdir().expect("tempdir");
        fs::write(temp.path().join("index.md"), "---\n[broken\n---\n# Home").expect("write note");

        let first = scan_vault(temp.path(), &TemboConfig::default()).expect("first scan");
        let second = scan_vault(temp.path(), &TemboConfig::default()).expect("second scan");

        assert_eq!(first.scan_stats.added, 1);
        assert_eq!(second.scan_stats.unchanged, 1);
        assert_eq!(second.scan_stats.reused, 1);
        assert_eq!(second.diagnostics.len(), 1);
        assert_eq!(
            second.diagnostics[0].kind,
            crate::diagnostics::DiagnosticKind::InvalidFrontmatter
        );
        assert!(temp.path().join(".tembo/state/state.db").is_file());
    }

    #[test]
    fn tracks_added_changed_and_deleted_files_across_scans() {
        let temp = tempdir().expect("tempdir");
        fs::write(temp.path().join("alpha.md"), "# Alpha").expect("write alpha");
        fs::write(temp.path().join("beta.md"), "# Beta").expect("write beta");
        scan_vault(temp.path(), &TemboConfig::default()).expect("initial scan");

        thread::sleep(Duration::from_millis(5));
        fs::write(temp.path().join("alpha.md"), "# Alpha updated").expect("update alpha");
        fs::remove_file(temp.path().join("beta.md")).expect("remove beta");
        fs::write(temp.path().join("gamma.md"), "# Gamma").expect("write gamma");

        let next = scan_vault(temp.path(), &TemboConfig::default()).expect("second scan");

        assert_eq!(next.scan_stats.changed, 1);
        assert_eq!(next.scan_stats.added, 1);
        assert_eq!(next.scan_stats.deleted, 1);
    }
}
