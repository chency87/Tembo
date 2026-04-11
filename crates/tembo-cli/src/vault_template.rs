use std::fs;
use std::path::Path;

use tembo_core::{RenderTheme, TemboError};

const CONFIG_TEMPLATE: &str = r#"strict = false

[site]
title = "Tembo Vault"

[theme]
# Available built-in themes: paper, midnight, moss, starter.
# You can customize these in .tembo/themes/
name = "starter"

[agent.provider]
kind = "deterministic"

[render]
css = ".tembo/site-overrides.css"
"#;

const INDEX_TEMPLATE: &str = r#"---
title: Home
---

# Tembo Demo Vault

Tembo turns a local vault into a browsable knowledge server with linked notes, rendered pages, and queryable structure.

## Start Here

- Open [[SUMMARY]] for the main document index.
- Add Markdown notes anywhere in this directory.
- Use wikilinks like `&#91;&#91;Note Title&#93;&#93;` or normal Markdown links to connect notes.
- Use `tembo session append` to create editable session history under `sessions/`.
- Run `tembo serve` from the vault root to preview everything in the browser.

## What Tembo Serves

- A rendered HTML page for each note
- A sidebar explorer for moving through the vault
- Breadcrumbs, backlinks, and section navigation when available
"#;

const SUMMARY_TEMPLATE: &str = r#"# Summary
"#;

const CSS_TEMPLATE: &str = r#"/* Loaded after the active theme stylesheet.
   For a full theme bundle, customize .tembo/themes/<name>/layouts/ and static/. */

:root {
  --tembo-accent: #335c67;
}

a {
  color: var(--tembo-accent);
}
"#;

const THEME_CSS_TEMPLATE: &str = r#"/* Starter theme bundle for Tembo.
   Modern, flat aesthetic inspired by Quartz. */

:root {
  --tembo-accent: #1f5f8b;
  --tembo-accent-soft: color-mix(in srgb, var(--tembo-accent) 8%, transparent);
  --tembo-border: #e6ddd3;
}

body {
  font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
}

.app-header {
  border-bottom: 1px solid var(--tembo-border);
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  padding-left: 0;
  padding-right: 0;
  margin-bottom: 2.5rem;
}

.app-title {
  font-weight: 700;
  letter-spacing: -0.03em;
}

.app-subtitle {
  max-width: 36rem;
  opacity: 0.8;
}

.site-nav, .toc, .backlinks, .note-card {
  border: none;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  padding: 0;
}

.site-nav-folder,
.site-nav a,
.backlinks a,
.toc a {
  border-radius: 6px;
  transition: background 0.1s ease;
}

.site-nav-folder:hover,
.site-nav a:hover,
.backlinks a:hover,
.toc a:hover {
  background: var(--tembo-accent-soft);
}

.site-nav strong {
  background: var(--tembo-accent-soft);
  border-left: 2px solid var(--tembo-accent);
  border-radius: 4px;
}

.note-card h2 {
  margin-top: 2.5rem;
  border-bottom: 1px solid var(--tembo-border);
  padding-bottom: 0.3rem;
}

@media (max-width: 760px) {
  .app-header {
    border-bottom: 1px solid var(--tembo-border);
  }
}
"#;

const THEME_PAGE_TEMPLATE: &str = r#"{% extends "baseof.html" %}
{% block main %}
<article class="note-card note-card--starter">{{ page.body_html | safe }}</article>
{% endblock %}
"#;

const THEME_BASEOF_TEMPLATE: &str = r#"<!doctype html>
<html lang="{{ site.language }}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{{ page.title }} | {{ site.title }}</title>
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

pub(crate) fn create_vault(path: &Path) -> Result<(), TemboError> {
    ensure_target_directory(path)?;

    fs::create_dir_all(path.join(".tembo"))?;
    fs::create_dir_all(path.join(".tembo/themes"))?;
    write_new_file(&path.join(".tembo/config.toml"), CONFIG_TEMPLATE)?;
    write_new_file(&path.join("index.md"), INDEX_TEMPLATE)?;
    write_new_file(&path.join("SUMMARY.md"), SUMMARY_TEMPLATE)?;
    write_new_file(&path.join(".tembo/site-overrides.css"), CSS_TEMPLATE)?;

    // Write all built-in themes
    for theme in RenderTheme::all_themes() {
        let data = theme.theme_data();
        let theme_dir = path.join(".tembo/themes").join(data.slug);
        fs::create_dir_all(theme_dir.join("static/css"))?;
        fs::create_dir_all(theme_dir.join("layouts"))?;

        write_new_file(
            &theme_dir.join("theme.toml"),
            &format!("name = \"Tembo {}\"\n", data.name),
        )?;
        write_new_file(&theme_dir.join("static/css/main.css"), data.stylesheet)?;
        write_new_file(&theme_dir.join("layouts/page.html"), THEME_PAGE_TEMPLATE)?;
        write_new_file(
            &theme_dir.join("layouts/baseof.html"),
            THEME_BASEOF_TEMPLATE,
        )?;
    }

    // Write starter theme (which is our enhanced default for new vaults)
    let starter_dir = path.join(".tembo/themes/starter");
    fs::create_dir_all(starter_dir.join("layouts/_partials"))?;
    fs::create_dir_all(starter_dir.join("static/css"))?;
    write_new_file(
        &starter_dir.join("theme.toml"),
        "name = \"Tembo Starter\"\n",
    )?;
    write_new_file(&starter_dir.join("static/css/main.css"), THEME_CSS_TEMPLATE)?;
    write_new_file(&starter_dir.join("layouts/page.html"), THEME_PAGE_TEMPLATE)?;
    write_new_file(
        &starter_dir.join("layouts/baseof.html"),
        THEME_BASEOF_TEMPLATE,
    )?;

    Ok(())
}

fn ensure_target_directory(path: &Path) -> Result<(), TemboError> {
    if path.exists() {
        if !path.is_dir() {
            return Err(TemboError::InvalidVaultOperation(format!(
                "{} exists and is not a directory",
                path.display()
            )));
        }

        let mut entries = fs::read_dir(path)?;
        if entries.next().is_some() {
            return Err(TemboError::InvalidVaultOperation(format!(
                "{} already exists and is not empty",
                path.display()
            )));
        }
    } else {
        fs::create_dir_all(path)?;
    }

    Ok(())
}

fn write_new_file(path: &Path, contents: &str) -> Result<(), TemboError> {
    if path.exists() {
        return Err(TemboError::InvalidVaultOperation(format!(
            "refusing to overwrite existing file {}",
            path.display()
        )));
    }

    fs::write(path, contents)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::create_vault;

    #[test]
    fn create_vault_bootstraps_expected_template_files() {
        let temp = tempdir().expect("tempdir");
        let vault = temp.path().join("demo-vault");

        create_vault(&vault).expect("create vault");

        assert!(vault.join(".tembo/config.toml").exists());
        assert!(vault.join("index.md").exists());
        assert!(vault.join("SUMMARY.md").exists());
        assert!(vault.join(".tembo/site-overrides.css").exists());
        assert!(vault.join(".tembo/themes/starter/theme.toml").exists());
        assert!(vault.join(".tembo/themes/paper/theme.toml").exists());
        assert!(vault.join(".tembo/themes/midnight/theme.toml").exists());
        assert!(vault.join(".tembo/themes/moss/theme.toml").exists());
        assert!(
            vault
                .join(".tembo/themes/starter/static/css/main.css")
                .exists()
        );
        assert!(
            vault
                .join(".tembo/themes/starter/layouts/page.html")
                .exists()
        );
        assert!(!vault.join("site-overrides.css").exists());

        let config = fs::read_to_string(vault.join(".tembo/config.toml")).expect("read config");
        assert!(config.contains("[theme]"));
        assert!(config.contains("name = \"starter\""));
        assert!(config.contains("css = \".tembo/site-overrides.css\""));
    }

    #[test]
    fn create_vault_rejects_non_empty_directory() {
        let temp = tempdir().expect("tempdir");
        let vault = temp.path().join("demo-vault");
        fs::create_dir_all(&vault).expect("create vault dir");
        fs::write(vault.join("existing.md"), "# Existing").expect("write existing file");

        let error = create_vault(&vault).expect_err("non-empty directory should fail");

        assert!(error.to_string().contains("is not empty"));
    }
}
