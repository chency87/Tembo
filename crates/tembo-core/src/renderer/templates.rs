use crate::config::{RenderTheme, TemboConfig};
use crate::error::{Result, TemboError};
use crate::renderer::page::PageTemplateData;
use minijinja::{Environment, context};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const BASEOF_TEMPLATE: &str = r#"<!doctype html>
<html lang="{{ site.language }}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{{ page.title }}</title>
  {{ page.stylesheet_links_html | safe }}
  {% include "_partials/head_meta.html" %}
  {% include "_partials/css_vars.html" %}
</head>
<body>
  <div class="app-shell">
    {% include "_partials/header.html" %}
    <main class="app-layout">
      <aside class="app-sidebar">
        {% include "_partials/site_nav.html" %}
        {% include "_partials/graph_view.html" %}
      </aside>
      <section class="app-content">
        {% block main %}{% endblock %}
      </section>
      <aside class="app-context">
        {% include "_partials/toc.html" %}
        {% include "_partials/backlinks.html" %}
      </aside>
    </main>
  </div>
  {% include "_partials/scripts.html" %}
</body>
</html>"#;

const PAGE_TEMPLATE: &str = r#"{% extends "baseof.html" %}
{% block main %}
<article class="note-card">{{ page.body_html | safe }}</article>
{% endblock %}"#;

const HOME_TEMPLATE: &str = r#"{% extends "page.html" %}"#;

const PARTIAL_HEAD_META: &str = r#"<meta name="generator" content="Tembo">
<meta name="tembo-base-url" content="{{ site.base_url }}">
<meta name="tembo-node-path" content="{{ page.path }}">"#;

const PARTIAL_CSS_VARS: &str = r#"<style>
:root {
{% for key, value in site.params %}
  --tembo-{{ key | replace("_", "-") }}: {{ value }};
{% endfor %}
}
</style>"#;

const PARTIAL_HEADER: &str = r#"<header class="app-header">
  <div class="app-header-top">
    <div class="app-heading">
      <p class="app-eyebrow">{{ site.title }}</p>
      {{ page.breadcrumbs_html | safe }}
      <h1 class="app-title">{{ page.title }}</h1>
    </div>
    <div class="app-search">
      <input type="search" id="search-input" placeholder="Search knowledge..." aria-label="Search">
      <div id="search-results" class="search-results-dropdown"></div>
    </div>
  </div>
  <p class="app-subtitle">A local knowledge server for connected notes, assets, and queryable context.</p>
</header>"#;

const PARTIAL_SITE_NAV: &str = r#"{{ page.site_nav_html | safe }}"#;
const PARTIAL_TOC: &str = r#"{{ page.toc_html | safe }}"#;
const PARTIAL_BACKLINKS: &str = r#"<section class="backlinks">
  <h2>Backlinks</h2>
  {% if page.backlinks %}
    <ul class="backlinks-list">
      {% for entry in page.backlinks %}
        <li>
          <a href="{{ entry.href }}" class="backlink-title">{{ entry.title }}</a>
          {% if entry.context %}
            <p class="backlink-context">{{ entry.context }}</p>
          {% endif %}
        </li>
      {% endfor %}
    </ul>
  {% else %}
    <p class="no-backlinks">No backlinks found.</p>
  {% endif %}
</section>"#;
const PARTIAL_GRAPH_VIEW: &str = r#"<section class="graph-view">
  <h2>Interactive Graph</h2>
  <div id="graph-container"></div>
</section>"#;
const PARTIAL_SCRIPTS: &str = r##"<script src="https://d3js.org/d3.v7.min.js"></script>
<script>
document.addEventListener('DOMContentLoaded', function() {
  const container = document.getElementById('graph-container');
  if (!container) return;

  const baseUrl = document.querySelector('meta[name="tembo-base-url"]')?.getAttribute('content') || '/';
  const currentNodeId = document.querySelector('meta[name="tembo-node-path"]')?.getAttribute('content');
  const graphUrl = baseUrl.endsWith('/') ? baseUrl + '_tembo/graph.json' : baseUrl + '/_tembo/graph.json';

  fetch(graphUrl)
    .then(response => response.json())
    .then(data => {
      // Local Graph Logic: Filter for current node and neighbors
      let nodes = data.nodes;
      let edges = data.edges;

      if (currentNodeId) {
        const neighborIds = new Set();
        neighborIds.add(currentNodeId);
        
        edges.forEach(edge => {
          if (edge.source === currentNodeId) neighborIds.add(edge.target);
          if (edge.target === currentNodeId) neighborIds.add(edge.source);
        });

        nodes = nodes.filter(node => neighborIds.has(node.id));
        edges = edges.filter(edge => neighborIds.has(edge.source) && neighborIds.has(edge.target));
      }

      const width = container.clientWidth;
      const height = container.clientHeight || 300;

      const svg = d3.select("#graph-container")
        .append("svg")
        .attr("width", "100%")
        .attr("height", height)
        .attr("viewBox", [0, 0, width, height]);

      const g = svg.append("g");

      svg.call(d3.zoom()
        .extent([[0, 0], [width, height]])
        .scaleExtent([0.1, 8])
        .on("zoom", (event) => {
          g.attr("transform", event.transform);
        }));

      const simulation = d3.forceSimulation(nodes)
        .force("link", d3.forceLink(edges).id(d => d.id).distance(100))
        .force("charge", d3.forceManyBody().strength(-150))
        .force("center", d3.forceCenter(width / 2, height / 2));

      const link = g.append("g")
        .attr("stroke", "var(--tembo-border, #e6ddd3)")
        .attr("stroke-opacity", 0.6)
        .selectAll("line")
        .data(edges)
        .join("line")
        .attr("stroke-width", 1);

      const node = g.append("g")
        .attr("stroke", "#fff")
        .attr("stroke-width", 1.5)
        .selectAll("circle")
        .data(nodes)
        .join("circle")
        .attr("r", 6)
        .attr("fill", d => d.id === currentNodeId ? "var(--tembo-accent, #d9a35f)" : (d.entity_type === 'Note' ? "var(--tembo-link, #9a3f24)" : "#d9a35f"))
        .attr("cursor", d => d.url ? "pointer" : "default")
        .on("click", (event, d) => {
          if (d.url) {
            window.location.href = d.url;
          }
        })
        .call(drag(simulation));

      const label = g.append("g")
        .selectAll("text")
        .data(nodes)
        .join("text")
        .attr("dy", -10)
        .attr("text-anchor", "middle")
        .attr("font-size", "10px")
        .attr("fill", "var(--tembo-muted, #6f6259)")
        .text(d => d.title);

      simulation.on("tick", () => {
        link
          .attr("x1", d => d.source.x)
          .attr("y1", d => d.source.y)
          .attr("x2", d => d.target.x)
          .attr("y2", d => d.target.y);

        node
          .attr("cx", d => d.x)
          .attr("cy", d => d.y);

        label
          .attr("x", d => d.x)
          .attr("y", d => d.y);
      });

      function drag(simulation) {
        function dragstarted(event) {
          if (!event.active) simulation.alphaTarget(0.3).restart();
          event.subject.fx = event.subject.x;
          event.subject.fy = event.subject.y;
        }
        function dragged(event) {
          event.subject.fx = event.x;
          event.subject.fy = event.y;
        }
        function dragended(event) {
          if (!event.active) simulation.alphaTarget(0);
          event.subject.fx = null;
          event.subject.fy = null;
        }
        return d3.drag()
          .on("start", dragstarted)
          .on("drag", dragged)
          .on("end", dragended);
      }
    })
    .catch(err => console.error("Error loading graph:", err));

  // Search Implementation
  const searchInput = document.getElementById('search-input');
  const searchResults = document.getElementById('search-results');

  if (searchInput && searchResults) {
    searchInput.addEventListener('input', debounce(function(e) {
      const query = e.target.value.trim();
      if (query.length < 2) {
        searchResults.innerHTML = '';
        searchResults.classList.remove('show');
        return;
      }

      fetch(`/api/search?q=${encodeURIComponent(query)}`)
        .then(response => response.json())
        .then(results => {
          if (results.length === 0) {
            searchResults.innerHTML = '<div class="search-no-results">No results found</div>';
          } else {
            searchResults.innerHTML = results.map(r => `
              <a href="${r.path.replace('.md', '.html')}" class="search-result-item">
                <div class="search-result-title">${r.title}</div>
                <div class="search-result-snippet">${r.snippet}</div>
              </a>
            `).join('');
          }
          searchResults.classList.add('show');
        });
    }, 300));

    document.addEventListener('click', function(e) {
      if (!searchInput.contains(e.target) && !searchResults.contains(e.target)) {
        searchResults.classList.remove('show');
      }
    });
  }

  function debounce(func, wait) {
    let timeout;
    return function() {
      const context = this, args = arguments;
      clearTimeout(timeout);
      timeout = setTimeout(() => func.apply(context, args), wait);
    };
  }
});
</script>"##;

const HOOK_LINK: &str = r#"<a href="{{ hook.destination | safe }}"{% if hook.title %} title="{{ hook.title }}"{% endif %}{% if hook.is_external %} rel="external noopener" target="_blank"{% endif %}>{{ hook.text | safe }}</a>"#;
const HOOK_IMAGE: &str = r#"<img src="{{ hook.destination | safe }}" alt="{{ hook.alt }}"{% if hook.title %} title="{{ hook.title }}"{% endif %}>"#;
const HOOK_HEADING: &str =
    r#"<h{{ hook.level }} id="{{ hook.id }}">{{ hook.text | safe }}</h{{ hook.level }}>"#;
const HOOK_CODEBLOCK: &str = r#"<pre><code{% if hook.language %} class="language-{{ hook.language }}"{% endif %}>{{ hook.code }}</code></pre>"#;
const HOOK_WIKILINK: &str = r#"{% if hook.is_embed and hook.is_image %}<img src="{{ hook.destination | safe }}" alt="{{ hook.label }}" class="wikilink-embed">{% elif hook.is_embed %}<a href="{{ hook.destination | safe }}" class="wikilink-embed">{{ hook.label }}</a>{% elif hook.is_broken %}<span class="broken-link{% if hook.is_embed %} wikilink-embed{% endif %}" data-target="{{ hook.raw_target }}">{{ hook.label }}</span>{% else %}<a href="{{ hook.destination | safe }}">{{ hook.label }}</a>{% endif %}"#;

pub(crate) struct TemplateCatalog {
    env: Environment<'static>,
    custom_hooks: BTreeSet<String>,
    custom_shortcodes: BTreeSet<String>,
    fingerprint: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SiteTemplateData {
    pub(crate) title: String,
    pub(crate) base_url: String,
    pub(crate) language: String,
    pub(crate) params: BTreeMap<String, String>,
}

impl TemplateCatalog {
    pub(crate) fn load(root: &Path, config: &TemboConfig) -> Result<Self> {
        let mut templates = builtin_templates();
        let mut custom_hooks = BTreeSet::new();
        let mut custom_shortcodes = BTreeSet::new();

        if let Some(theme_root) = active_theme_root(root, config) {
            overlay_templates(
                &mut templates,
                &theme_root.join("layouts"),
                &mut custom_hooks,
                &mut custom_shortcodes,
            )?;
        }

        overlay_templates(
            &mut templates,
            &root.join(".tembo/layouts"),
            &mut custom_hooks,
            &mut custom_shortcodes,
        )?;

        let fingerprint = template_fingerprint(&templates);
        let mut env = Environment::new();
        for (name, source) in templates {
            let leaked_name: &'static str = Box::leak(name.into_boxed_str());
            let leaked_source: &'static str = Box::leak(source.into_boxed_str());
            env.add_template(leaked_name, leaked_source)
                .map_err(|error| TemboError::Template(error.to_string()))?;
        }

        Ok(Self {
            env,
            custom_hooks,
            custom_shortcodes,
            fingerprint,
        })
    }

    pub(crate) fn render_page(
        &self,
        node_path: &str,
        page: &PageTemplateData,
        site: &SiteTemplateData,
    ) -> Result<String> {
        let template_name = select_page_template_name(&self.env, node_path, page.is_home);
        let template = self
            .env
            .get_template(&template_name)
            .map_err(|error| TemboError::Template(error.to_string()))?;
        template
            .render(context!(page => page, site => site))
            .map_err(|error| TemboError::Template(error.to_string()))
    }

    pub(crate) fn render_shortcode<T: Serialize>(
        &self,
        name: &str,
        value: &T,
    ) -> Result<Option<String>> {
        if !self.custom_shortcodes.contains(name) {
            return Ok(None);
        }
        let template_name = format!("_shortcodes/{name}.html");
        let Ok(template) = self.env.get_template(&template_name) else {
            return Ok(None);
        };
        template
            .render(context!(shortcode => value))
            .map(Some)
            .map_err(|error| TemboError::Template(error.to_string()))
    }

    pub(crate) fn render_hook<T: Serialize>(
        &self,
        name: &str,
        value: &T,
    ) -> Result<Option<String>> {
        if !self.custom_hooks.contains(name) {
            return Ok(None);
        }
        let template_name = format!("_markup/{name}.html");
        let Ok(template) = self.env.get_template(&template_name) else {
            return Ok(None);
        };
        template
            .render(context!(hook => value))
            .map(Some)
            .map_err(|error| TemboError::Template(error.to_string()))
    }

    pub(crate) fn has_hook(&self, name: &str) -> bool {
        self.custom_hooks.contains(name)
    }

    pub(crate) fn has_shortcodes(&self) -> bool {
        !self.custom_shortcodes.is_empty()
    }

    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

pub(crate) fn active_theme_root(root: &Path, config: &TemboConfig) -> Option<PathBuf> {
    if let Some(theme_dir) = config.render.theme_dir.clone() {
        return Some(theme_dir);
    }

    if RenderTheme::parse(&config.theme.name).is_some() {
        None
    } else {
        Some(root.join(".tembo/themes").join(&config.theme.name))
    }
}

fn builtin_templates() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("baseof.html".to_string(), BASEOF_TEMPLATE.to_string()),
        ("page.html".to_string(), PAGE_TEMPLATE.to_string()),
        ("home.html".to_string(), HOME_TEMPLATE.to_string()),
        (
            "_partials/head_meta.html".to_string(),
            PARTIAL_HEAD_META.to_string(),
        ),
        (
            "_partials/css_vars.html".to_string(),
            PARTIAL_CSS_VARS.to_string(),
        ),
        (
            "_partials/header.html".to_string(),
            PARTIAL_HEADER.to_string(),
        ),
        (
            "_partials/site_nav.html".to_string(),
            PARTIAL_SITE_NAV.to_string(),
        ),
        ("_partials/toc.html".to_string(), PARTIAL_TOC.to_string()),
        (
            "_partials/backlinks.html".to_string(),
            PARTIAL_BACKLINKS.to_string(),
        ),
        (
            "_partials/graph_view.html".to_string(),
            PARTIAL_GRAPH_VIEW.to_string(),
        ),
        (
            "_partials/scripts.html".to_string(),
            PARTIAL_SCRIPTS.to_string(),
        ),
        ("_markup/link.html".to_string(), HOOK_LINK.to_string()),
        ("_markup/image.html".to_string(), HOOK_IMAGE.to_string()),
        ("_markup/heading.html".to_string(), HOOK_HEADING.to_string()),
        (
            "_markup/codeblock.html".to_string(),
            HOOK_CODEBLOCK.to_string(),
        ),
        (
            "_markup/wikilink.html".to_string(),
            HOOK_WIKILINK.to_string(),
        ),
    ])
}

fn overlay_templates(
    target: &mut BTreeMap<String, String>,
    layouts_dir: &Path,
    custom_hooks: &mut BTreeSet<String>,
    custom_shortcodes: &mut BTreeSet<String>,
) -> Result<()> {
    if !layouts_dir.is_dir() {
        return Ok(());
    }

    load_templates_recursive(
        target,
        layouts_dir,
        layouts_dir,
        custom_hooks,
        custom_shortcodes,
    )
}

fn load_templates_recursive(
    target: &mut BTreeMap<String, String>,
    root: &Path,
    current: &Path,
    custom_hooks: &mut BTreeSet<String>,
    custom_shortcodes: &mut BTreeSet<String>,
) -> Result<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            load_templates_recursive(target, root, &path, custom_hooks, custom_shortcodes)?;
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .expect("layout path should stay under layouts root")
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(name) = relative
            .strip_prefix("_markup/")
            .and_then(|value| value.strip_suffix(".html"))
        {
            custom_hooks.insert(name.to_string());
        }
        if let Some(name) = relative
            .strip_prefix("_shortcodes/")
            .and_then(|value| value.strip_suffix(".html"))
        {
            custom_shortcodes.insert(name.to_string());
        }
        let contents = fs::read_to_string(&path)?;
        target.insert(relative, contents);
    }

    Ok(())
}

fn select_page_template_name(env: &Environment<'_>, node_path: &str, is_home: bool) -> String {
    if is_home && env.get_template("home.html").is_ok() {
        return "home.html".to_string();
    }

    let path = Path::new(node_path);
    let mut candidates = Vec::new();
    if let Some(parent) = path.parent() {
        let mut current = Some(parent);
        while let Some(dir) = current {
            let rendered = dir.to_string_lossy().replace('\\', "/");
            if !rendered.is_empty() {
                candidates.push(format!("{rendered}/page.html"));
            }
            current = dir.parent();
        }
    }
    candidates.push("page.html".to_string());

    candidates
        .into_iter()
        .find(|candidate| env.get_template(candidate).is_ok())
        .unwrap_or_else(|| "page.html".to_string())
}

fn template_fingerprint(templates: &BTreeMap<String, String>) -> String {
    let mut hasher = blake3::Hasher::new();
    for (name, source) in templates {
        hasher.update(name.as_bytes());
        hasher.update(&[0]);
        hasher.update(source.as_bytes());
        hasher.update(&[0]);
    }
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::{TemplateCatalog, active_theme_root};
    use crate::config::{TemboConfig, ThemeConfig};
    use minijinja::context;
    use std::collections::BTreeMap;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn resolves_named_theme_from_vault_when_explicit_dir_is_absent() {
        let root = tempdir().expect("root");
        let theme_root = root.path().join(".tembo/themes/garden");
        fs::create_dir_all(&theme_root).expect("theme root");

        let config = TemboConfig {
            theme: ThemeConfig {
                name: "garden".to_string(),
            },
            ..TemboConfig::default()
        };

        assert_eq!(
            active_theme_root(root.path(), &config).as_deref(),
            Some(theme_root.as_path())
        );
    }

    #[test]
    fn project_partials_override_theme_partials() {
        let root = tempdir().expect("root");
        let theme_layouts = root.path().join(".tembo/themes/garden/layouts/_partials");
        let project_layouts = root.path().join(".tembo/layouts/_partials");
        fs::create_dir_all(&theme_layouts).expect("theme partial dir");
        fs::create_dir_all(&project_layouts).expect("project partial dir");
        fs::write(
            theme_layouts.join("header.html"),
            "<header>theme {{ page.title }}</header>",
        )
        .expect("write theme header");
        fs::write(
            project_layouts.join("header.html"),
            "<header>project {{ page.title }}</header>",
        )
        .expect("write project header");

        let config = TemboConfig {
            theme: ThemeConfig {
                name: "garden".to_string(),
            },
            ..TemboConfig::default()
        };

        let catalog = TemplateCatalog::load(root.path(), &config).expect("catalog");
        let template = catalog
            .env
            .get_template("_partials/header.html")
            .expect("template");
        let output = template
            .render(context!(page => crate::renderer::page::PageTemplateData {
                path: "index.md".to_string(),
                title: "Home".to_string(),
                entity_type: "Note".to_string(),
                body_html: String::new(),
                breadcrumbs: vec![],
                breadcrumbs_html: String::new(),
                toc: vec![],
                toc_html: String::new(),
                backlinks: vec![],
                backlinks_html: String::new(),
                site_nav: vec![],
                site_nav_html: String::new(),
                stylesheet_hrefs: vec![],
                stylesheet_links_html: String::new(),
                is_home: true,
            }, site => super::SiteTemplateData {
                title: "Tembo".to_string(),
                base_url: "/".to_string(),
                language: "en".to_string(),
                params: BTreeMap::new(),
            }))
            .expect("render");

        assert!(output.contains("project Home"));
    }
}
