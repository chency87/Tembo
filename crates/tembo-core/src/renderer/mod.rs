mod graph;
mod links;
mod page;
mod paths;
mod styles;
mod templates;

use crate::build_state::{
    BuildState, CopiedAssetState, RenderedPageState, deleted_asset_output_paths,
    deleted_render_output_paths,
};
use crate::config::TemboConfig;
use crate::domain::{NodeRow, VaultIndex};
use crate::error::{Result, TemboError};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;

pub(crate) use page::{BacklinkEntry, BreadcrumbEntry, SiteNavEntry, TocEntry};
pub(crate) use styles::StylesheetAssets;

#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub source_path: String,
    pub output_path: String,
    pub title: String,
    pub backlink_count: usize,
    pub reused: bool,
}

#[derive(Debug, Clone, Default)]
pub struct IncrementalRenderStats {
    pub rendered_pages: usize,
    pub reused_pages: usize,
    pub copied_assets: usize,
    pub reused_assets: usize,
    pub deleted_outputs: usize,
}

#[derive(Debug, Clone)]
pub struct RenderedSite {
    pub pages: Vec<RenderedPage>,
    pub asset_count: usize,
    pub diagnostics_count: usize,
    pub render_stats: IncrementalRenderStats,
}

#[derive(Debug)]
struct WriteJob {
    output_path: std::path::PathBuf,
    html: String,
}

struct RenderContext<'a> {
    output_dir: &'a Path,
    index: &'a VaultIndex,
    note_link_index: &'a links::NoteLinkIndex,
    note_output_paths: &'a BTreeMap<String, std::path::PathBuf>,
    note_lookup: &'a BTreeMap<&'a str, &'a NodeRow>,
    backlinks: &'a BTreeMap<&'a str, Vec<(String, Option<String>)>>,
    stylesheets: &'a StylesheetAssets,
    templates: &'a templates::TemplateCatalog,
    config: &'a TemboConfig,
    site_nav_index: &'a [(&'a str, &'a str)],
    site_data: &'a templates::SiteTemplateData,
    render_fingerprint: &'a str,
}

pub fn render_site(root: &Path, output_dir: &Path, config: &TemboConfig) -> Result<RenderedSite> {
    let index = crate::build_index(root, config)?;
    render_site_from_index(root, output_dir, &index, config)
}

pub fn render_site_from_index(
    root: &Path,
    output_dir: &Path,
    index: &VaultIndex,
    config: &TemboConfig,
) -> Result<RenderedSite> {
    let mut build_state = BuildState::load(root)?;
    fs::create_dir_all(output_dir)?;
    let managed_output_dir = output_dir.join("_tembo");
    if managed_output_dir.exists() {
        fs::remove_dir_all(&managed_output_dir)?;
    }
    let stylesheets = styles::write_stylesheets(root, output_dir, config)?;
    let templates = templates::TemplateCatalog::load(root, config)?;
    let render_fingerprint = render_fingerprint(config, templates.fingerprint(), &stylesheets);

    let note_output_paths = index
        .nodes
        .iter()
        .filter(|node| node.content_raw.is_some())
        .map(|node| (node.path.clone(), paths::note_output_path(&node.path)))
        .collect::<BTreeMap<_, _>>();

    let graph_data = graph::generate_graph_data(index, &note_output_paths);
    let graph_json = serde_json::to_string(&graph_data).expect("graph data should serialize");
    fs::write(managed_output_dir.join("graph.json"), graph_json)?;

    let note_lookup = index
        .nodes
        .iter()
        .map(|node| (node.path.as_str(), node))
        .collect::<BTreeMap<_, _>>();

    let backlinks = links::build_backlinks(&index.edges);
    let note_link_index = links::build_note_link_index(&index.nodes);
    let site_nav_index = index
        .nodes
        .iter()
        .filter(|node| node.content_raw.is_some())
        .map(|node| (node.path.as_str(), node.title.as_str()))
        .collect::<Vec<_>>();
    let site_data = templates::SiteTemplateData {
        title: config.site.title.clone(),
        base_url: config.site.base_url.clone(),
        language: config.site.language.clone(),
        params: config
            .params
            .iter()
            .map(|(key, value)| (key.clone(), value.to_string().trim_matches('"').to_string()))
            .collect(),
    };
    let (writer_tx, writer_rx) =
        sync_channel::<WriteJob>(writer_queue_capacity(note_output_paths.len()));
    let writer_handle = thread::spawn(move || -> std::io::Result<()> {
        for job in writer_rx {
            if let Some(parent) = job.output_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(job.output_path, job.html)?;
        }
        Ok(())
    });
    let prior_rendered_pages = build_state.rendered_pages.clone();
    let render_context = RenderContext {
        output_dir,
        index,
        note_link_index: &note_link_index,
        note_output_paths: &note_output_paths,
        note_lookup: &note_lookup,
        backlinks: &backlinks,
        stylesheets: &stylesheets,
        templates: &templates,
        config,
        site_nav_index: &site_nav_index,
        site_data: &site_data,
        render_fingerprint: &render_fingerprint,
    };
    let mut pages_and_state = index
        .nodes
        .par_iter()
        .filter(|node| node.content_raw.is_some())
        .map_with(writer_tx.clone(), |writer_tx, node| {
            render_note_page(
                node,
                &render_context,
                prior_rendered_pages.get(&node.path),
                writer_tx,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    drop(writer_tx);
    match writer_handle.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(error.into()),
        Err(_) => {
            return Err(TemboError::InvalidVaultOperation(
                "writer thread panicked during render".to_string(),
            ));
        }
    }

    let current_note_paths = index
        .nodes
        .iter()
        .filter(|node| node.content_raw.is_some())
        .map(|node| node.path.clone())
        .collect::<BTreeSet<_>>();
    let mut render_stats = IncrementalRenderStats::default();
    let mut next_rendered_pages = BTreeMap::new();
    let mut pages = Vec::with_capacity(pages_and_state.len());
    for (page, state) in pages_and_state.drain(..) {
        if page.reused {
            render_stats.reused_pages += 1;
        } else {
            render_stats.rendered_pages += 1;
        }
        next_rendered_pages.insert(page.source_path.clone(), state);
        pages.push(page);
    }
    render_stats.deleted_outputs += remove_deleted_note_outputs(
        output_dir,
        &deleted_render_output_paths(&prior_rendered_pages, &current_note_paths)?,
    )?;
    let prior_copied_assets = build_state.copied_assets.clone();
    let next_copied_assets = copy_assets(
        root,
        output_dir,
        index,
        &prior_copied_assets,
        &mut render_stats,
    )?;
    render_stats.deleted_outputs += remove_deleted_asset_outputs(
        output_dir,
        &deleted_asset_output_paths(&prior_copied_assets, &next_copied_assets)?,
    )?;
    build_state.rendered_pages = next_rendered_pages;
    build_state.copied_assets = next_copied_assets;
    build_state.save(root)?;
    pages.sort_by(|left, right| left.output_path.cmp(&right.output_path));

    Ok(RenderedSite {
        pages,
        asset_count: index.assets.len(),
        diagnostics_count: index.diagnostics.len(),
        render_stats,
    })
}

fn render_note_page(
    node: &NodeRow,
    context: &RenderContext<'_>,
    prior_state: Option<&RenderedPageState>,
    writer_tx: &SyncSender<WriteJob>,
) -> Result<(RenderedPage, RenderedPageState)> {
    let output_relative = context
        .note_output_paths
        .get(&node.path)
        .expect("note output path exists")
        .clone();
    let output_path = context.output_dir.join(&output_relative);
    let backlink_sources = context
        .backlinks
        .get(node.path.as_str())
        .cloned()
        .unwrap_or_default();
    let reused = prior_state
        .filter(|state| {
            state.source_content_hash == node.content_hash
                && state.render_fingerprint == context.render_fingerprint
                && state.backlink_sources
                    == backlink_sources
                        .iter()
                        .map(|(s, _)| s.clone())
                        .collect::<Vec<_>>()
                && output_path.is_file()
        })
        .is_some();
    if reused {
        let page = RenderedPage {
            source_path: node.path.clone(),
            output_path: output_relative.to_string_lossy().replace('\\', "/"),
            title: node.title.clone(),
            backlink_count: backlink_sources.len(),
            reused: true,
        };
        let state = RenderedPageState {
            output_path: page.output_path.clone(),
            source_content_hash: node.content_hash.clone(),
            render_fingerprint: context.render_fingerprint.to_string(),
            backlink_sources: backlink_sources.into_iter().map(|(s, _)| s).collect(),
        };
        return Ok((page, state));
    }

    let rendered_body = links::render_note_body(
        node,
        &context.index.edges,
        context.note_link_index,
        context.note_output_paths,
        &output_relative,
        context.templates,
        context.config,
    );
    let backlink_rows = context
        .backlinks
        .get(node.path.as_str())
        .into_iter()
        .flatten()
        .filter_map(|(source_path, context_snippet)| {
            context.note_lookup.get(source_path.as_str()).map(|n| {
                (
                    n,
                    paths::relative_href(
                        &output_relative,
                        context
                            .note_output_paths
                            .get(&n.path)
                            .expect("source note output path exists"),
                    ),
                    context_snippet,
                )
            })
        })
        .map(|(source_node, href, context_snippet)| BacklinkEntry {
            title: source_node.title.clone(),
            href,
            context: context_snippet.clone(),
        })
        .collect::<Vec<_>>();
    let site_nav = build_site_nav(
        node,
        context.site_nav_index,
        context.note_output_paths,
        &output_relative,
    );
    let breadcrumbs = build_breadcrumbs(node);
    let toc = rendered_body
        .toc
        .iter()
        .map(|entry| TocEntry {
            level: entry.level,
            title: entry.title.clone(),
            href: format!("#{}", entry.slug),
        })
        .collect::<Vec<_>>();
    let stylesheet_hrefs = styles::stylesheet_hrefs(&output_relative, context.stylesheets);
    let page_data = page::PageTemplateData {
        path: node.path.clone(),
        title: node.title.clone(),
        entity_type: node.entity_type.as_str().to_string(),
        body_html: rendered_body.body_html,
        breadcrumbs: breadcrumbs.clone(),
        breadcrumbs_html: page::render_breadcrumbs(&breadcrumbs),
        toc: toc.clone(),
        toc_html: page::render_toc(&toc),
        backlinks: backlink_rows.clone(),
        backlinks_html: page::render_backlinks(&backlink_rows),
        site_nav: site_nav.clone(),
        site_nav_html: page::render_site_nav(&site_nav),
        stylesheet_links_html: page::render_stylesheet_links(&stylesheet_hrefs),
        stylesheet_hrefs,
        is_home: node.path == "index.md",
    };
    let page_html = context
        .templates
        .render_page(&node.path, &page_data, context.site_data)?;
    writer_tx
        .send(WriteJob {
            output_path,
            html: page_html,
        })
        .map_err(|_| {
            TemboError::InvalidVaultOperation(
                "writer thread stopped before rendered page could be written".to_string(),
            )
        })?;

    let page = RenderedPage {
        source_path: node.path.clone(),
        output_path: output_relative.to_string_lossy().replace('\\', "/"),
        title: node.title.clone(),
        backlink_count: backlink_rows.len(),
        reused: false,
    };
    let state = RenderedPageState {
        output_path: page.output_path.clone(),
        source_content_hash: node.content_hash.clone(),
        render_fingerprint: context.render_fingerprint.to_string(),
        backlink_sources: backlink_sources.into_iter().map(|(s, _)| s).collect(),
    };
    Ok((page, state))
}

fn writer_queue_capacity(note_count: usize) -> usize {
    let parallelism = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(4);
    note_count.clamp(1, parallelism * 4)
}

fn build_breadcrumbs(node: &NodeRow) -> Vec<BreadcrumbEntry> {
    let path = Path::new(&node.path);
    let mut breadcrumbs = path
        .parent()
        .map(|parent| {
            parent
                .components()
                .filter_map(|component| match component {
                    std::path::Component::Normal(value) => {
                        Some(display_segment(&value.to_string_lossy()))
                    }
                    _ => None,
                })
                .map(|label| BreadcrumbEntry { label })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    breadcrumbs.push(BreadcrumbEntry {
        label: node.title.clone(),
    });
    breadcrumbs
}

fn display_segment(value: &str) -> String {
    value.replace(['-', '_'], " ")
}

fn build_site_nav(
    node: &NodeRow,
    site_nav_index: &[(&str, &str)],
    note_output_paths: &BTreeMap<String, std::path::PathBuf>,
    current_output_path: &Path,
) -> Vec<SiteNavEntry> {
    let mut roots = Vec::<NavNode>::new();

    for (source_path, title) in site_nav_index {
        let components = Path::new(source_path)
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>();
        insert_nav_node(
            &mut roots,
            &components,
            title,
            *source_path == node.path,
            &paths::relative_href(
                current_output_path,
                note_output_paths
                    .get(*source_path)
                    .expect("site nav output path exists"),
            ),
        );
    }

    roots.into_iter().map(NavNode::into_entry).collect()
}

#[derive(Debug)]
struct NavNode {
    title: String,
    href: Option<String>,
    is_current: bool,
    is_expanded: bool,
    children: Vec<NavNode>,
}

impl NavNode {
    fn folder(title: String) -> Self {
        Self {
            title,
            href: None,
            is_current: false,
            is_expanded: false,
            children: Vec::new(),
        }
    }

    fn file(title: String, href: String, is_current: bool) -> Self {
        Self {
            title,
            href: Some(href),
            is_current,
            is_expanded: false,
            children: Vec::new(),
        }
    }

    fn into_entry(self) -> SiteNavEntry {
        SiteNavEntry {
            title: self.title,
            href: self.href,
            is_current: self.is_current,
            is_expanded: self.is_expanded || self.is_current,
            children: self.children.into_iter().map(NavNode::into_entry).collect(),
        }
    }
}

fn insert_nav_node(
    nodes: &mut Vec<NavNode>,
    components: &[String],
    title: &str,
    is_current: bool,
    href: &str,
) -> bool {
    if components.is_empty() {
        return false;
    }

    if components.len() == 1 {
        nodes.push(NavNode::file(
            title.to_string(),
            href.to_string(),
            is_current,
        ));
        nodes.sort_by(|left, right| left.title.cmp(&right.title));
        return is_current;
    }

    let folder_name = display_segment(&components[0]);
    let index = nodes
        .iter()
        .position(|node| node.href.is_none() && node.title == folder_name)
        .unwrap_or_else(|| {
            nodes.push(NavNode::folder(folder_name.clone()));
            nodes.len() - 1
        });

    let child_current = insert_nav_node(
        &mut nodes[index].children,
        &components[1..],
        title,
        is_current,
        href,
    );
    if child_current {
        nodes[index].is_expanded = true;
    }
    nodes.sort_by(|left, right| {
        let left_folder = left.href.is_none();
        let right_folder = right.href.is_none();
        right_folder
            .cmp(&left_folder)
            .then_with(|| left.title.cmp(&right.title))
    });
    child_current
}

fn copy_assets(
    root: &Path,
    output_dir: &Path,
    index: &VaultIndex,
    prior_assets: &BTreeMap<String, CopiedAssetState>,
    render_stats: &mut IncrementalRenderStats,
) -> Result<BTreeMap<String, CopiedAssetState>> {
    let asset_hashes = index
        .nodes
        .iter()
        .filter(|node| node.content_raw.is_none())
        .map(|node| (node.path.as_str(), node.content_hash.as_str()))
        .collect::<BTreeMap<_, _>>();
    let mut next_assets = BTreeMap::new();
    for asset in &index.assets {
        let source_path = root.join(&asset.path);
        let target_path = output_dir.join(&asset.path);
        let Some(content_hash) = asset_hashes.get(asset.path.as_str()) else {
            continue;
        };
        let should_copy = prior_assets
            .get(&asset.path)
            .map(|state| state.source_content_hash != *content_hash || !target_path.is_file())
            .unwrap_or(true);
        if should_copy {
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(source_path, &target_path)?;
            render_stats.copied_assets += 1;
        } else {
            render_stats.reused_assets += 1;
        }
        next_assets.insert(
            asset.path.clone(),
            CopiedAssetState {
                output_path: asset.path.clone(),
                source_content_hash: (*content_hash).to_string(),
            },
        );
    }

    Ok(next_assets)
}

fn remove_deleted_note_outputs(output_dir: &Path, outputs: &[String]) -> Result<usize> {
    remove_deleted_outputs(output_dir, outputs.iter().cloned())
}

fn remove_deleted_asset_outputs(output_dir: &Path, outputs: &[String]) -> Result<usize> {
    remove_deleted_outputs(output_dir, outputs.iter().cloned())
}

fn remove_deleted_outputs<I>(output_dir: &Path, outputs: I) -> Result<usize>
where
    I: IntoIterator<Item = String>,
{
    let mut deleted = 0;
    for output in outputs {
        let path = output_dir.join(output);
        match fs::remove_file(&path) {
            Ok(()) => deleted += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(deleted)
}

fn render_fingerprint(
    config: &TemboConfig,
    template_fingerprint: &str,
    stylesheets: &StylesheetAssets,
) -> String {
    #[derive(Serialize)]
    struct RenderFingerprint<'a> {
        config: &'a TemboConfig,
        templates: &'a str,
        stylesheet_fingerprint: &'a str,
        theme_path: String,
        custom_path: Option<String>,
    }

    let payload = serde_json::to_vec(&RenderFingerprint {
        config,
        templates: template_fingerprint,
        stylesheet_fingerprint: &stylesheets.fingerprint,
        theme_path: stylesheets.theme_path.to_string_lossy().to_string(),
        custom_path: stylesheets
            .custom_path
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
    })
    .expect("render fingerprint should serialize");
    blake3::hash(&payload).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::render_site;
    use crate::config::TemboConfig;
    use std::fs;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn renders_html_pages_backlinks_and_assets() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::create_dir_all(vault.path().join("notes")).expect("notes dir");
        fs::create_dir_all(vault.path().join("images")).expect("images dir");
        fs::write(
            vault.path().join("notes/alpha.md"),
            "# Alpha\n\nSee [[Beta]] and ![[images/logo.png]].",
        )
        .expect("write alpha");
        fs::write(
            vault.path().join("notes/beta.md"),
            "# Beta\n\nBack to [[Alpha]] and broken [[Missing]].",
        )
        .expect("write beta");
        fs::write(vault.path().join("images/logo.png"), b"pngdata").expect("write image");

        let rendered =
            render_site(vault.path(), output.path(), &TemboConfig::default()).expect("render site");

        assert_eq!(rendered.pages.len(), 2);
        assert_eq!(rendered.asset_count, 1);
        assert_eq!(rendered.render_stats.rendered_pages, 2);

        let alpha_html =
            fs::read_to_string(output.path().join("notes/alpha.html")).expect("read alpha html");
        let beta_html =
            fs::read_to_string(output.path().join("notes/beta.html")).expect("read beta html");

        assert!(alpha_html.contains("href=\"beta.html\""));
        assert!(alpha_html.contains("class=\"breadcrumbs\""));
        assert!(alpha_html.contains("<nav class=\"site-nav\">"));
        assert!(alpha_html.contains("<details open>"));
        assert!(alpha_html.contains("href=\"beta.html\">Beta</a>"));
        assert!(alpha_html.contains("src=\"../images/logo.png\""));
        assert!(alpha_html.contains("href=\"../_tembo/theme-paper.css\""));
        assert!(beta_html.contains("<h2>Backlinks</h2>"));
        assert!(beta_html.contains("aria-current=\"page\">"));
        assert!(beta_html.contains("href=\"alpha.html\">Alpha</a>"));
        assert!(beta_html.contains("class=\"broken-link\""));
        assert!(output.path().join("images/logo.png").exists());
        assert!(output.path().join("_tembo/theme-paper.css").exists());
    }

    #[test]
    fn rewrites_markdown_note_links_to_rendered_html_routes() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::create_dir_all(vault.path().join("raw")).expect("raw dir");
        fs::write(
            vault.path().join("SUMMARY.md"),
            "# Summary\n\n- [Overview](./overview.md)\n",
        )
        .expect("write summary");
        fs::write(vault.path().join("raw/overview.md"), "# Overview").expect("write overview");

        render_site(vault.path(), output.path(), &TemboConfig::default()).expect("render site");

        let summary_html =
            fs::read_to_string(output.path().join("SUMMARY.html")).expect("read summary html");

        assert!(summary_html.contains("href=\"raw/overview.html\""));
    }

    #[test]
    fn renders_table_of_contents_with_heading_ids() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::write(
            vault.path().join("index.md"),
            "# Home\n\n## First Section\n\nBody\n\n### Details\n",
        )
        .expect("write note");

        render_site(vault.path(), output.path(), &TemboConfig::default()).expect("render site");

        let html = fs::read_to_string(output.path().join("index.html")).expect("read html");

        assert!(html.contains("<nav class=\"toc\">"));
        assert!(html.contains("href=\"#first-section\""));
        assert!(html.contains("href=\"#details\""));
        assert!(html.contains("<h2 id=\"first-section\">First Section</h2>"));
        assert!(html.contains("<h3 id=\"details\">Details</h3>"));
    }

    #[test]
    fn renders_hierarchical_explorer_with_open_current_branch() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::create_dir_all(vault.path().join("guides/nested")).expect("guides dir");
        fs::write(vault.path().join("index.md"), "# Home").expect("write home");
        fs::write(vault.path().join("guides/alpha.md"), "# Alpha").expect("write alpha");
        fs::write(vault.path().join("guides/nested/beta.md"), "# Beta").expect("write beta");

        render_site(vault.path(), output.path(), &TemboConfig::default()).expect("render site");

        let beta_html =
            fs::read_to_string(output.path().join("guides/nested/beta.html")).expect("read html");

        assert!(beta_html.contains("<span class=\"site-nav-folder\">guides</span>"));
        assert!(beta_html.contains("<span class=\"site-nav-folder\">nested</span>"));
        assert!(beta_html.contains(
            "<details open><summary><span class=\"site-nav-folder\">guides</span></summary>"
        ));
        assert!(beta_html.contains("href=\"../alpha.html\">alpha</a>"));
        assert!(beta_html.contains("aria-current=\"page\">beta</strong>"));
    }

    #[test]
    fn renders_custom_stylesheet_override() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");
        let custom_css_path = vault.path().join("site-overrides.css");

        fs::create_dir_all(vault.path().join("notes")).expect("notes dir");
        fs::write(vault.path().join("notes/alpha.md"), "# Alpha").expect("write alpha");
        fs::write(&custom_css_path, "body{letter-spacing:.02em}").expect("write custom css");

        let config = TemboConfig {
            theme: crate::config::ThemeConfig {
                name: "midnight".to_string(),
            },
            render: crate::config::RenderStylesConfig {
                theme_dir: None,
                custom_css: Some(custom_css_path.clone()),
            },
            ..TemboConfig::default()
        };

        render_site(vault.path(), output.path(), &config).expect("render site");

        let alpha_html =
            fs::read_to_string(output.path().join("notes/alpha.html")).expect("read alpha html");
        let custom_css =
            fs::read_to_string(output.path().join("_tembo/custom.css")).expect("read custom css");

        assert!(alpha_html.contains("href=\"../_tembo/theme-midnight.css\""));
        assert!(alpha_html.contains("href=\"../_tembo/custom.css\""));
        assert_eq!(custom_css, "body{letter-spacing:.02em}");
    }

    #[test]
    fn reuses_unchanged_pages_and_assets_on_second_render() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::create_dir_all(vault.path().join("images")).expect("images dir");
        fs::write(
            vault.path().join("index.md"),
            "# Home\n\n![[images/logo.png]]",
        )
        .expect("write note");
        fs::write(vault.path().join("images/logo.png"), b"pngdata").expect("write image");

        let first = render_site(vault.path(), output.path(), &TemboConfig::default())
            .expect("first render");
        let second = render_site(vault.path(), output.path(), &TemboConfig::default())
            .expect("second render");

        assert_eq!(first.render_stats.rendered_pages, 1);
        assert_eq!(second.render_stats.rendered_pages, 0);
        assert_eq!(second.render_stats.reused_pages, 1);
        assert_eq!(second.render_stats.reused_assets, 1);
        assert!(second.pages.iter().all(|page| page.reused));
    }

    #[test]
    fn rerenders_pages_when_backlink_sets_change() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::write(vault.path().join("alpha.md"), "# Alpha").expect("write alpha");
        fs::write(vault.path().join("beta.md"), "# Beta\n\n[[Alpha]]").expect("write beta");
        render_site(vault.path(), output.path(), &TemboConfig::default()).expect("first render");

        thread::sleep(Duration::from_millis(5));
        fs::write(vault.path().join("gamma.md"), "# Gamma\n\n[[Alpha]]").expect("write gamma");

        let second = render_site(vault.path(), output.path(), &TemboConfig::default())
            .expect("second render");

        let page_states = second
            .pages
            .iter()
            .map(|page| (page.source_path.as_str(), page.reused))
            .collect::<std::collections::BTreeMap<_, _>>();

        assert_eq!(second.render_stats.rendered_pages, 2);
        assert_eq!(page_states.get("alpha.md"), Some(&false));
        assert_eq!(page_states.get("beta.md"), Some(&true));
        assert_eq!(page_states.get("gamma.md"), Some(&false));
    }

    #[test]
    fn removes_deleted_note_output_files() {
        let vault = tempdir().expect("vault tempdir");
        let output = tempdir().expect("output tempdir");

        fs::write(vault.path().join("index.md"), "# Home").expect("write note");
        render_site(vault.path(), output.path(), &TemboConfig::default()).expect("first render");
        fs::remove_file(vault.path().join("index.md")).expect("remove note");

        let second = render_site(vault.path(), output.path(), &TemboConfig::default())
            .expect("second render");

        assert_eq!(second.pages.len(), 0);
        assert_eq!(second.render_stats.deleted_outputs, 1);
        assert!(!output.path().join("index.html").exists());
    }
}
