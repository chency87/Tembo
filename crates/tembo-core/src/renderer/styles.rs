use crate::config::{RenderTheme, RenderThemeData, TemboConfig};
use crate::error::{Result, TemboError};
use crate::renderer::paths::relative_href;
use crate::renderer::templates::active_theme_root;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(crate) struct StylesheetAssets {
    pub(crate) theme_path: PathBuf,
    pub(crate) custom_path: Option<PathBuf>,
    pub(crate) fingerprint: String,
}

const STRUCTURED_THEME_TEMPLATE: &str = "layouts/page.html";
const PRIMARY_THEME_STYLESHEET: &str = "static/css/main.css";

pub(crate) fn write_stylesheets(
    root: &Path,
    output_dir: &Path,
    config: &TemboConfig,
) -> Result<StylesheetAssets> {
    let style_dir = output_dir.join("_tembo");
    fs::create_dir_all(&style_dir)?;

    let (theme_path, mut fingerprint_parts) =
        if let Some(theme_dir) = active_theme_root(root, config) {
            let theme_path = load_custom_theme(output_dir, &theme_dir)?;
            (
                theme_path,
                vec![
                    b"custom-theme".to_vec(),
                    theme_dir.to_string_lossy().as_bytes().to_vec(),
                ],
            )
        } else {
            let builtin_theme = RenderTheme::parse(&config.theme.name).unwrap_or_default();
            let theme_path = write_builtin_theme(output_dir, builtin_theme)?;
            (
                theme_path,
                vec![
                    b"builtin-theme".to_vec(),
                    builtin_theme.slug().as_bytes().to_vec(),
                ],
            )
        };

    let custom_path = if let Some(source_path) = config.render.custom_css.as_ref() {
        if !source_path.is_file() {
            return Err(TemboError::InvalidVaultOperation(format!(
                "configured custom stylesheet {} does not exist or is not a file",
                source_path.display()
            )));
        }
        let target_path = PathBuf::from("_tembo").join("custom.css");
        fs::copy(source_path, output_dir.join(&target_path))?;
        fingerprint_parts.push(b"custom-css".to_vec());
        fingerprint_parts.push(source_path.to_string_lossy().as_bytes().to_vec());
        Some(target_path)
    } else {
        None
    };

    let fingerprint = fingerprint_parts
        .into_iter()
        .fold(blake3::Hasher::new(), |mut hasher, part| {
            hasher.update(&part);
            hasher.update(&[0]);
            hasher
        })
        .finalize()
        .to_hex()
        .to_string();

    Ok(StylesheetAssets {
        theme_path,
        custom_path,
        fingerprint,
    })
}

pub(crate) fn stylesheet_hrefs(
    current_output_path: &Path,
    stylesheets: &StylesheetAssets,
) -> Vec<String> {
    let mut hrefs = vec![relative_href(current_output_path, &stylesheets.theme_path)];
    if let Some(custom_path) = stylesheets.custom_path.as_ref() {
        hrefs.push(relative_href(current_output_path, custom_path));
    }
    hrefs
}

fn write_builtin_theme(output_dir: &Path, theme: RenderTheme) -> Result<PathBuf> {
    let theme_filename = format!("theme-{}.css", theme.slug());
    let theme_path = PathBuf::from("_tembo").join(theme_filename);
    fs::write(output_dir.join(&theme_path), theme.stylesheet())?;
    Ok(theme_path)
}

fn load_custom_theme(output_dir: &Path, theme_dir: &Path) -> Result<PathBuf> {
    if !theme_dir.is_dir() {
        return Err(TemboError::InvalidVaultOperation(format!(
            "custom theme directory {} does not exist or is not a directory",
            theme_dir.display()
        )));
    }

    let manifest_path = theme_dir.join("theme.toml");
    if manifest_path.exists() {
        let contents = fs::read_to_string(&manifest_path)?;
        toml::from_str::<toml::Table>(&contents).map_err(|error| TemboError::InvalidConfig {
            path: manifest_path.display().to_string(),
            message: error.to_string(),
        })?;
    }

    let source_css_relative = resolve_theme_file(theme_dir, &[PRIMARY_THEME_STYLESHEET])
        .ok_or_else(|| {
            TemboError::InvalidVaultOperation(format!(
                "custom theme directory {} is missing {}",
                theme_dir.display(),
                PRIMARY_THEME_STYLESHEET,
            ))
        })?;
    let source_css = theme_dir.join(&source_css_relative);
    if !source_css.is_file() {
        return Err(TemboError::InvalidVaultOperation(format!(
            "custom theme stylesheet {} is not a file",
            source_css.display()
        )));
    }

    let target_root = output_dir.join("_tembo/theme");
    if target_root.exists() {
        fs::remove_dir_all(&target_root)?;
    }
    fs::create_dir_all(&target_root)?;

    copy_theme_assets(theme_dir, theme_dir, &target_root)?;

    Ok(PathBuf::from("_tembo/theme").join(source_css_relative))
}

fn copy_theme_assets(root: &Path, source_dir: &Path, target_dir: &Path) -> Result<()> {
    for entry in fs::read_dir(source_dir)? {
        let entry = entry?;
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .expect("theme asset path should stay under theme root");
        let file_name = relative
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default();

        if file_name == "theme.toml"
            || relative == Path::new(STRUCTURED_THEME_TEMPLATE)
            || relative.starts_with("layouts")
        {
            continue;
        }

        let target_path = target_dir.join(relative);
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&target_path)?;
            copy_theme_assets(root, &path, target_dir)?;
        } else {
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&path, &target_path)?;
        }
    }

    Ok(())
}

fn resolve_theme_file(theme_dir: &Path, candidates: &[&str]) -> Option<PathBuf> {
    candidates
        .iter()
        .map(Path::new)
        .find(|candidate| theme_dir.join(candidate).exists())
        .map(Path::to_path_buf)
}

impl RenderTheme {
    pub fn theme_data(self) -> RenderThemeData {
        RenderThemeData {
            slug: self.slug(),
            name: match self {
                Self::Paper => "Paper",
                Self::Midnight => "Midnight",
                Self::Moss => "Moss",
                Self::Quartz => "Quartz",
            },
            stylesheet: self.stylesheet(),
        }
    }
}

trait ThemeStylesheet {
    fn slug(self) -> &'static str;
    fn stylesheet(self) -> &'static str;
}

impl ThemeStylesheet for RenderTheme {
    fn slug(self) -> &'static str {
        match self {
            RenderTheme::Paper => "paper",
            RenderTheme::Midnight => "midnight",
            RenderTheme::Moss => "moss",
            RenderTheme::Quartz => "quartz",
        }
    }

    fn stylesheet(self) -> &'static str {
        match self {
            RenderTheme::Quartz => concat!(
                ":root{color-scheme:light;--bg:#ffffff;--panel:#f8f8f8;--panel-strong:#f0f0f0;",
                "--text:#2b2b2b;--muted:#5c5c5c;--link:#2e8b57;--border:#e4e4e4;--accent:#2e8b57;",
                "--shadow:transparent}*{box-sizing:border-box}body{margin:0;font-family:",
                "system-ui,-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;line-height:1.6;",
                "background:var(--bg);color:var(--text)}.app-shell{max-width:1200px;margin:0 auto;padding:1.5rem}",
                ".app-header{border-bottom:1px solid var(--border);margin-bottom:2.5rem;padding:1rem 0}.app-header-top{display:flex;justify-content:space-between;align-items:center;gap:2rem}.app-heading{min-width:0}",
                ".app-search{position:relative;flex-shrink:0;width:280px}#search-input{width:100%;padding:.5rem 1rem;border-radius:8px;border:1px solid var(--border);background:var(--panel);font-size:.9rem;transition:border-color 0.2s}#search-input:focus{outline:none;border-color:var(--link)}",
                ".search-results-dropdown{position:absolute;top:100%;right:0;width:350px;max-height:400px;overflow-y:auto;background:var(--bg);border:1px solid var(--border);border-radius:8px;box-shadow:0 8px 20px rgba(0,0,0,0.1);z-index:1000;display:none;margin-top:.5rem}.search-results-dropdown.show{display:block}",
                ".search-result-item{display:block;padding:.8rem;text-decoration:none;border-bottom:1px solid var(--border);transition:background 0.2s}.search-result-item:last-child{border-bottom:none}.search-result-item:hover{background:var(--panel-strong)}",
                ".search-result-title{font-weight:600;color:var(--link);margin-bottom:.1rem}.search-result-snippet{font-size:.8rem;color:var(--muted);line-height:1.4}.search-no-results{padding:1rem;text-align:center;color:var(--muted)}",
                ".app-eyebrow{margin:0 0 .2rem;font-size:.7rem;letter-spacing:.1em;text-transform:uppercase;color:var(--muted)}",
                ".app-title{margin:0;font-size:clamp(1.8rem,3vw,2.8rem);line-height:1.1;font-weight:700;letter-spacing:-0.02em}",
                ".breadcrumbs{display:flex;flex-wrap:wrap;gap:.4rem;margin:0 0 .5rem;padding:0;list-style:none;color:var(--muted);font-size:.85rem}",
                ".breadcrumbs li+li:before{content:\"/\";margin-right:.4rem;opacity:.5}.app-subtitle{max-width:32rem;margin:.5rem 0 0;color:var(--muted);font-size:.9rem}",
                ".app-layout{display:grid;grid-template-columns:240px minmax(0,1fr) 260px;gap:3rem;align-items:start}",
                ".app-sidebar,.app-context{position:sticky;top:2rem}.app-context:empty,.app-sidebar:empty{display:none}",
                ".site-nav h2,.toc h2,.backlinks h2,.graph-view h2{margin:0 0 .8rem;font-size:.7rem;font-weight:600;letter-spacing:.05em;text-transform:uppercase;color:var(--muted)}",
                ".site-nav ul,.backlinks ul,.toc ul{margin:0;padding:0;list-style:none}",
                ".site-nav li+li,.backlinks li+li,.toc li+li{margin-top:.2rem}.site-nav details{margin-top:.2rem}",
                ".site-nav summary{list-style:none;cursor:pointer;padding:.2rem .1rem}.site-nav summary::-webkit-details-marker{display:none}",
                ".site-nav a,.backlinks a,.toc a{display:block;padding:.3rem .5rem;border-radius:4px;text-decoration:none;transition:background 0.1s ease;color:var(--text)}",
                ".site-nav a:hover,.backlinks a:hover,.toc a:hover{background:var(--panel-strong);color:var(--link)}.site-nav-folder{display:block;padding:.3rem .5rem;border-radius:4px;color:var(--muted);font-weight:600}",
                ".toc-level-3 a{padding-left:.8rem}.toc-level-4 a{padding-left:1.2rem}.site-nav strong{display:block;padding:.3rem .5rem;border-radius:4px;background:var(--panel-strong);color:var(--link);font-weight:600}",
                ".note-card article>h1,.note-card>h1,.note-card h1:first-child{margin-top:0;font-size:2.4rem;letter-spacing:-0.03em;line-height:1.2}.app-content{min-width:0}",
                ".app-context{display:grid;gap:2rem}a{color:var(--link);text-decoration:none;transition:opacity 0.2s ease}a:hover{text-decoration:underline}",
                "p,li{font-size:1rem;color:var(--text);margin-bottom:1.2rem}p:last-child{margin-bottom:0}",
                ".broken-link{color:#d00;border-bottom:1px dotted currentColor}",
                "blockquote{margin:2rem 0;padding:.8rem 1.5rem;border-left:4px solid var(--link);background:var(--panel);color:var(--muted);font-style:italic;border-radius:0 8px 8px 0}",
                "blockquote p{margin-bottom:.5rem}blockquote p:last-child{margin-bottom:0}",
                "pre{margin:1.5rem 0;padding:1.2rem;background:#1e1e1e;color:#d4d4d4;border-radius:10px;overflow-x:auto;font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;font-size:.9rem;line-height:1.5;border:1px solid #333}",
                "code{font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;font-size:.9em;background:var(--panel-strong);padding:.2rem .4rem;border-radius:4px;color:var(--link)}",
                "pre code{background:transparent;padding:0;border-radius:0;color:inherit;font-size:inherit}",
                "table{width:100%;border-collapse:collapse;margin:2rem 0;font-size:.95rem}th,td{padding:.8rem 1rem;border:1px solid var(--border);text-align:left}",
                "th{background:var(--panel);font-weight:600}tr:nth-child(even){background:var(--bg)}",
                "hr{border:none;border-top:1px solid var(--border);margin:3rem 0}",
                "ul,ol{padding-left:1.5rem;margin-bottom:1.5rem}li{margin-bottom:.5rem}",
                ".task-list-item{list-style-type:none;padding-left:0}.task-list-item-checkbox{margin-right:.6rem;vertical-align:middle}",
                ".wikilink-embed{display:block;margin:1.2rem 0;max-width:100%;border-radius:8px;border:1px solid var(--border);box-shadow:0 2px 8px rgba(0,0,0,0.05)}",
                ".graph-view{margin-top:1.2rem;border-top:1px solid var(--border);padding-top:1.2rem}",
                "#graph-container{width:100%;height:280px;background:var(--bg);border-radius:8px;border:1px solid var(--border);cursor:grab}#graph-container:active{cursor:grabbing}",
                ".backlinks-list li{margin-bottom:1rem}.backlink-title{font-weight:600;font-size:.95rem;color:var(--text)}",
                ".backlink-context{margin:.3rem 0 0 .6rem;font-size:.8rem;color:var(--muted);line-height:1.4;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden;border-left:2px solid var(--border);padding-left:.6rem}",
                "@media (max-width:1080px){.app-layout{grid-template-columns:220px minmax(0,1fr)}.app-context{grid-column:1/-1;position:static;grid-template-columns:repeat(2,minmax(0,1fr))}}",
                "@media (max-width:760px){.app-layout{grid-template-columns:1fr}.app-content{order:1}.app-sidebar{order:2;position:static}",
                ".app-context{order:3;position:static;grid-template-columns:1fr}.app-header{flex-direction:column;align-items:start;padding:1rem 0;margin-bottom:1.5rem}",
                ".app-shell{padding:0 1.25rem}}"
            ),
            RenderTheme::Paper => concat!(
                ":root{color-scheme:light;--bg:#fbf9f6;--panel:#fff;--panel-strong:#f1ece3;",
                "--text:#1a1411;--muted:#6f6259;--link:#9a3f24;--border:#e6ddd3;--accent:#d9a35f;",
                "--shadow:transparent}*{box-sizing:border-box}body{margin:0;font-family:",
                "system-ui,-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;line-height:1.7;",
                "background:#fbf9f6;color:var(--text)}.app-shell{max-width:1320px;margin:0 auto;padding:1.1rem}",
                ".app-header{border-bottom:1px solid var(--border);margin-bottom:2rem;padding:1.2rem 1.4rem 1rem}.app-header-top{display:flex;justify-content:space-between;align-items:flex-start;gap:2rem}.app-heading{min-width:0}",
                ".app-search{position:relative;flex-shrink:0;width:300px}#search-input{width:100%;padding:.6rem 1rem;border-radius:20px;border:1px solid var(--border);background:var(--panel);font-size:.95rem;transition:border-color 0.2s}#search-input:focus{outline:none;border-color:var(--link)}",
                ".search-results-dropdown{position:absolute;top:100%;right:0;width:400px;max-height:500px;overflow-y:auto;background:var(--panel);border:1px solid var(--border);border-radius:12px;box-shadow:0 10px 25px rgba(0,0,0,0.1);z-index:1000;display:none;margin-top:.5rem}.search-results-dropdown.show{display:block}",
                ".search-result-item{display:block;padding:1rem;text-decoration:none;border-bottom:1px solid var(--border);transition:background 0.2s}.search-result-item:last-child{border-bottom:none}.search-result-item:hover{background:var(--panel-strong)}",
                ".search-result-title{font-weight:600;color:var(--link);margin-bottom:.2rem}.search-result-snippet{font-size:.85rem;color:var(--muted);line-height:1.4}.search-no-results{padding:1rem;text-align:center;color:var(--muted)}",
                ".app-eyebrow{margin:0 0 .3rem;font-size:.78rem;letter-spacing:.18em;text-transform:uppercase;color:var(--muted)}",
                ".app-title{margin:0;font-size:clamp(2rem,4vw,3.5rem);line-height:.98;font-weight:700;letter-spacing:-0.03em}",
                ".breadcrumbs{display:flex;flex-wrap:wrap;gap:.45rem;margin:0 0 .55rem;padding:0;list-style:none;color:var(--muted);font-size:.92rem}",
                ".breadcrumbs li+li:before{content:\"/\";margin-right:.45rem;opacity:.6}.app-subtitle{max-width:30rem;margin:0;color:var(--muted);font-size:1rem}",
                ".app-layout{display:grid;grid-template-columns:minmax(210px,250px) minmax(0,1fr) minmax(220px,280px);gap:2.5rem;align-items:start}",
                ".app-sidebar,.app-context{position:sticky;top:2rem}.app-context:empty,.app-sidebar:empty{display:none}",
                ".site-nav h2,.toc h2,.backlinks h2{margin:0 0 .9rem;font-size:.75rem;font-weight:600;letter-spacing:.1em;text-transform:uppercase;color:var(--muted)}",
                ".site-nav ul,.backlinks ul,.toc ul{margin:0;padding:0;list-style:none}",
                ".site-nav li+li,.backlinks li+li,.toc li+li{margin-top:.25rem}.site-nav details{margin-top:.25rem}",
                ".site-nav summary{list-style:none;cursor:pointer;padding:.3rem .1rem}.site-nav summary::-webkit-details-marker{display:none}",
                ".site-nav a,.backlinks a,.toc a{display:block;padding:.35rem .6rem;border-radius:6px;text-decoration:none;transition:background 0.1s ease}",
                ".site-nav a:hover,.backlinks a:hover,.toc a:hover{background:var(--panel-strong)}.site-nav-folder{display:block;padding:.35rem .6rem;border-radius:6px;color:var(--muted);font-weight:600}",
                ".toc-level-3 a{padding-left:1rem}.toc-level-4 a{padding-left:1.35rem}.site-nav strong{display:block;padding:.35rem .6rem;border-radius:6px;background:var(--panel-strong);color:var(--text);font-weight:600}",
                ".note-card article>h1,.note-card>h1,.note-card h1:first-child{margin-top:0;font-size:2.8rem;letter-spacing:-0.04em;line-height:1.1}.app-content{min-width:0}",
                ".app-context{display:grid;gap:2.5rem}a{color:var(--link);text-decoration-thickness:1px;text-underline-offset:2px;transition:opacity 0.2s ease}a:hover{opacity:0.8}",
                "p,li{font-size:1.05rem;color:var(--text);margin-bottom:1.2rem}p:last-child{margin-bottom:0}",
                ".broken-link{color:#b42318;border-bottom:1px dotted currentColor}",
                "blockquote{margin:2rem 0;padding:.8rem 1.5rem;border-left:4px solid var(--link);background:var(--panel);color:var(--muted);font-style:italic;border-radius:0 8px 8px 0}",
                "pre{margin:1.5rem 0;padding:1.2rem;background:#1e1e1e;color:#d4d4d4;border-radius:10px;overflow-x:auto;font-family:monospace;font-size:.9rem;line-height:1.5}",
                "code{font-family:monospace;font-size:.9em;background:var(--panel-strong);padding:.2rem .4rem;border-radius:4px;color:var(--link)}",
                "pre code{background:transparent;padding:0;color:inherit}",
                "table{width:100%;border-collapse:collapse;margin:2rem 0}th,td{padding:.8rem 1rem;border:1px solid var(--border);text-align:left}th{background:var(--panel)}",
                ".wikilink-embed{display:block;margin:1.5rem 0;max-width:100%;border-radius:12px;border:1px solid var(--border);box-shadow:0 4px 12px rgba(0,0,0,0.05)}",
                ".graph-view{margin-top:1.5rem;border-top:1px solid var(--border);padding-top:1.5rem}",
                "#graph-container{width:100%;height:300px;background:var(--panel);border-radius:12px;border:1px solid var(--border);cursor:grab}#graph-container:active{cursor:grabbing}",
                ".backlinks-list li{margin-bottom:1.2rem}.backlink-title{font-weight:600;font-size:1rem}",
                ".backlink-context{margin:.4rem 0 0 .8rem;font-size:.9rem;color:var(--muted);line-height:1.5;display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden;border-left:2px solid var(--border);padding-left:.8rem}",
                "@media (max-width:1080px){.app-layout{grid-template-columns:minmax(220px,250px) minmax(0,1fr)}.app-context{grid-column:1/-1;position:static;grid-template-columns:repeat(2,minmax(0,1fr))}}",
                "@media (max-width:760px){.app-layout{grid-template-columns:1fr}.app-content{order:1}.app-sidebar{order:2;position:static}",
                ".app-context{order:3;position:static;grid-template-columns:1fr}.app-header{flex-direction:column;align-items:start;padding:1.2rem 0;margin-bottom:1.5rem}",
                ".app-shell{padding:0 1.25rem}}"
            ),
            RenderTheme::Midnight => concat!(
                ":root{color-scheme:dark;--bg:#0b121b;--panel:#111926;--panel-strong:#1d2839;",
                "--text:#f0f6fc;--muted:#8b9eb0;--link:#7dd3fc;--border:#303d4d;--accent:#22d3ee;",
                "--shadow:transparent}*{box-sizing:border-box}body{margin:0;font-family:",
                "system-ui,-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;line-height:1.7;",
                "background:#0b121b;color:var(--text)}.app-shell{max-width:1320px;margin:0 auto;padding:1.1rem}",
                ".app-header{border-bottom:1px solid var(--border);margin-bottom:2rem;padding:1.2rem 1.4rem 1rem}.app-header-top{display:flex;justify-content:space-between;align-items:flex-start;gap:2rem}.app-heading{min-width:0}",
                ".app-search{position:relative;flex-shrink:0;width:300px}#search-input{width:100%;padding:.6rem 1rem;border-radius:20px;border:1px solid var(--border);background:var(--panel);font-size:.95rem;transition:border-color 0.2s}#search-input:focus{outline:none;border-color:var(--link)}",
                ".search-results-dropdown{position:absolute;top:100%;right:0;width:400px;max-height:500px;overflow-y:auto;background:var(--panel);border:1px solid var(--border);border-radius:12px;box-shadow:0 10px 25px rgba(0,0,0,0.1);z-index:1000;display:none;margin-top:.5rem}.search-results-dropdown.show{display:block}",
                ".search-result-item{display:block;padding:1rem;text-decoration:none;border-bottom:1px solid var(--border);transition:background 0.2s}.search-result-item:last-child{border-bottom:none}.search-result-item:hover{background:var(--panel-strong)}",
                ".search-result-title{font-weight:600;color:var(--link);margin-bottom:.2rem}.search-result-snippet{font-size:.85rem;color:var(--muted);line-height:1.4}.search-no-results{padding:1rem;text-align:center;color:var(--muted)}",
                ".app-eyebrow{margin:0 0 .3rem;font-size:.78rem;letter-spacing:.18em;text-transform:uppercase;color:var(--muted)}",
                ".app-title{margin:0;font-size:clamp(2rem,4vw,3.5rem);line-height:.98;font-weight:700;letter-spacing:-0.03em}",
                ".breadcrumbs{display:flex;flex-wrap:wrap;gap:.45rem;margin:0 0 .55rem;padding:0;list-style:none;color:var(--muted);font-size:.92rem}",
                ".breadcrumbs li+li:before{content:\"/\";margin-right:.45rem;opacity:.6}.app-subtitle{max-width:30rem;margin:0;color:var(--muted);font-size:1rem}",
                ".app-layout{display:grid;grid-template-columns:minmax(210px,250px) minmax(0,1fr) minmax(220px,280px);gap:2.5rem;align-items:start}",
                ".app-sidebar,.app-context{position:sticky;top:2rem}.app-context:empty,.app-sidebar:empty{display:none}",
                ".site-nav h2,.toc h2,.backlinks h2{margin:0 0 .9rem;font-size:.75rem;font-weight:600;letter-spacing:.1em;text-transform:uppercase;color:var(--muted)}",
                ".site-nav ul,.backlinks ul,.toc ul{margin:0;padding:0;list-style:none}",
                ".site-nav li+li,.backlinks li+li,.toc li+li{margin-top:.25rem}.site-nav details{margin-top:.25rem}",
                ".site-nav summary{list-style:none;cursor:pointer;padding:.3rem .1rem}.site-nav summary::-webkit-details-marker{display:none}",
                ".site-nav a,.backlinks a,.toc a{display:block;padding:.35rem .6rem;border-radius:6px;text-decoration:none;transition:background 0.1s ease}",
                ".site-nav a:hover,.backlinks a:hover,.toc a:hover{background:var(--panel-strong)}.site-nav-folder{display:block;padding:.35rem .6rem;border-radius:6px;color:var(--muted);font-weight:600}",
                ".toc-level-3 a{padding-left:1rem}.toc-level-4 a{padding-left:1.35rem}.site-nav strong{display:block;padding:.35rem .6rem;border-radius:6px;background:var(--panel-strong);color:var(--text);font-weight:600}",
                ".note-card article>h1,.note-card>h1,.note-card h1:first-child{margin-top:0;font-size:2.8rem;letter-spacing:-0.04em;line-height:1.1}.app-content{min-width:0}",
                ".app-context{display:grid;gap:2.5rem}a{color:var(--link);text-decoration-thickness:1px;text-underline-offset:2px;transition:opacity 0.2s ease}a:hover{opacity:0.8}",
                "p,li{font-size:1.05rem;color:var(--text);margin-bottom:1.2rem}p:last-child{margin-bottom:0}",
                ".broken-link{color:#fda4af;border-bottom:1px dotted currentColor}",
                "blockquote{margin:2rem 0;padding:.8rem 1.5rem;border-left:4px solid var(--link);background:var(--panel);color:var(--muted);font-style:italic;border-radius:0 8px 8px 0}",
                "pre{margin:1.5rem 0;padding:1.2rem;background:#1e1e1e;color:#d4d4d4;border-radius:10px;overflow-x:auto;font-family:monospace;font-size:.9rem;line-height:1.5}",
                "code{font-family:monospace;font-size:.9em;background:var(--panel-strong);padding:.2rem .4rem;border-radius:4px;color:var(--link)}",
                "pre code{background:transparent;padding:0;color:inherit}",
                "table{width:100%;border-collapse:collapse;margin:2rem 0}th,td{padding:.8rem 1rem;border:1px solid var(--border);text-align:left}th{background:var(--panel)}",
                ".wikilink-embed{display:block;margin:1.5rem 0;max-width:100%;border-radius:12px;border:1px solid var(--border);box-shadow:0 4px 12px rgba(0,0,0,0.2)}",
                ".graph-view{margin-top:1.5rem;border-top:1px solid var(--border);padding-top:1.5rem}",
                "#graph-container{width:100%;height:300px;background:var(--panel);border-radius:12px;border:1px solid var(--border);cursor:grab}#graph-container:active{cursor:grabbing}",
                ".backlinks-list li{margin-bottom:1.2rem}.backlink-title{font-weight:600;font-size:1rem}",
                ".backlink-context{margin:.4rem 0 0 .8rem;font-size:.9rem;color:var(--muted);line-height:1.5;display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden;border-left:2px solid var(--border);padding-left:.8rem}",
                "@media (max-width:1080px){.app-layout{grid-template-columns:minmax(220px,250px) minmax(0,1fr)}.app-context{grid-column:1/-1;position:static;grid-template-columns:repeat(2,minmax(0,1fr))}}",
                "@media (max-width:760px){.app-layout{grid-template-columns:1fr}.app-content{order:1}.app-sidebar{order:2;position:static}",
                ".app-context{order:3;position:static;grid-template-columns:1fr}.app-header{flex-direction:column;align-items:start;padding:1.2rem 0;margin-bottom:1.5rem}",
                ".app-shell{padding:0 1.25rem}}"
            ),
            RenderTheme::Moss => concat!(
                ":root{color-scheme:light;--bg:#f4f7f4;--panel:#fff;--panel-strong:#e2eddc;",
                "--text:#141f16;--muted:#5a6b5c;--link:#2b6c46;--border:#cedecd;--accent:#6aa36f;",
                "--shadow:transparent}*{box-sizing:border-box}body{margin:0;font-family:",
                "system-ui,-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;line-height:1.7;",
                "background:#f4f7f4;color:var(--text)}.app-shell{max-width:1320px;margin:0 auto;padding:1.1rem}",
                ".app-header{border-bottom:1px solid var(--border);margin-bottom:2rem;padding:1.2rem 1.4rem 1rem}.app-header-top{display:flex;justify-content:space-between;align-items:flex-start;gap:2rem}.app-heading{min-width:0}",
                ".app-search{position:relative;flex-shrink:0;width:300px}#search-input{width:100%;padding:.6rem 1rem;border-radius:20px;border:1px solid var(--border);background:var(--panel);font-size:.95rem;transition:border-color 0.2s}#search-input:focus{outline:none;border-color:var(--link)}",
                ".search-results-dropdown{position:absolute;top:100%;right:0;width:400px;max-height:500px;overflow-y:auto;background:var(--panel);border:1px solid var(--border);border-radius:12px;box-shadow:0 10px 25px rgba(0,0,0,0.1);z-index:1000;display:none;margin-top:.5rem}.search-results-dropdown.show{display:block}",
                ".search-result-item{display:block;padding:1rem;text-decoration:none;border-bottom:1px solid var(--border);transition:background 0.2s}.search-result-item:last-child{border-bottom:none}.search-result-item:hover{background:var(--panel-strong)}",
                ".search-result-title{font-weight:600;color:var(--link);margin-bottom:.2rem}.search-result-snippet{font-size:.85rem;color:var(--muted);line-height:1.4}.search-no-results{padding:1rem;text-align:center;color:var(--muted)}",
                ".app-eyebrow{margin:0 0 .3rem;font-size:.78rem;letter-spacing:.18em;text-transform:uppercase;color:var(--muted)}",
                ".app-title{margin:0;font-size:clamp(2rem,4vw,3.5rem);line-height:.98;font-weight:700;letter-spacing:-0.03em}",
                ".breadcrumbs{display:flex;flex-wrap:wrap;gap:.45rem;margin:0 0 .55rem;padding:0;list-style:none;color:var(--muted);font-size:.92rem}",
                ".breadcrumbs li+li:before{content:\"/\";margin-right:.45rem;opacity:.6}.app-subtitle{max-width:30rem;margin:0;color:var(--muted);font-size:1rem}",
                ".app-layout{display:grid;grid-template-columns:minmax(210px,250px) minmax(0,1fr) minmax(220px,280px);gap:2.5rem;align-items:start}",
                ".app-sidebar,.app-context{position:sticky;top:2rem}.app-context:empty,.app-sidebar:empty{display:none}",
                ".site-nav h2,.toc h2,.backlinks h2{margin:0 0 .9rem;font-size:.75rem;font-weight:600;letter-spacing:.1em;text-transform:uppercase;color:var(--muted)}",
                ".site-nav ul,.backlinks ul,.toc ul{margin:0;padding:0;list-style:none}",
                ".site-nav li+li,.backlinks li+li,.toc li+li{margin-top:.25rem}.site-nav details{margin-top:.25rem}",
                ".site-nav summary{list-style:none;cursor:pointer;padding:.3rem .1rem}.site-nav summary::-webkit-details-marker{display:none}",
                ".site-nav a,.backlinks a,.toc a{display:block;padding:.35rem .6rem;border-radius:6px;text-decoration:none;transition:background 0.1s ease}",
                ".site-nav a:hover,.backlinks a:hover,.toc a:hover{background:var(--panel-strong)}.site-nav-folder{display:block;padding:.35rem .6rem;border-radius:6px;color:var(--muted);font-weight:600}",
                ".toc-level-3 a{padding-left:1rem}.toc-level-4 a{padding-left:1.35rem}.site-nav strong{display:block;padding:.35rem .6rem;border-radius:6px;background:var(--panel-strong);color:var(--text);font-weight:600}",
                ".note-card article>h1,.note-card>h1,.note-card h1:first-child{margin-top:0;font-size:2.8rem;letter-spacing:-0.04em;line-height:1.1}.app-content{min-width:0}",
                ".app-context{display:grid;gap:2.5rem}a{color:var(--link);text-decoration-thickness:1px;text-underline-offset:2px;transition:opacity 0.2s ease}a:hover{opacity:0.8}",
                "p,li{font-size:1.05rem;color:var(--text);margin-bottom:1.2rem}p:last-child{margin-bottom:0}",
                ".broken-link{color:#9f1239;border-bottom:1px dotted currentColor}",
                "blockquote{margin:2rem 0;padding:.8rem 1.5rem;border-left:4px solid var(--link);background:var(--panel);color:var(--muted);font-style:italic;border-radius:0 8px 8px 0}",
                "pre{margin:1.5rem 0;padding:1.2rem;background:#1e1e1e;color:#d4d4d4;border-radius:10px;overflow-x:auto;font-family:monospace;font-size:.9rem;line-height:1.5}",
                "code{font-family:monospace;font-size:.9em;background:var(--panel-strong);padding:.2rem .4rem;border-radius:4px;color:var(--link)}",
                "pre code{background:transparent;padding:0;color:inherit}",
                "table{width:100%;border-collapse:collapse;margin:2rem 0}th,td{padding:.8rem 1rem;border:1px solid var(--border);text-align:left}th{background:var(--panel)}",
                ".wikilink-embed{display:block;margin:1.5rem 0;max-width:100%;border-radius:12px;border:1px solid var(--border);box-shadow:0 4px 12px rgba(0,0,0,0.05)}",
                ".graph-view{margin-top:1.5rem;border-top:1px solid var(--border);padding-top:1.5rem}",
                "#graph-container{width:100%;height:300px;background:var(--panel);border-radius:12px;border:1px solid var(--border);cursor:grab}#graph-container:active{cursor:grabbing}",
                ".backlinks-list li{margin-bottom:1.2rem}.backlink-title{font-weight:600;font-size:1rem}",
                ".backlink-context{margin:.4rem 0 0 .8rem;font-size:.9rem;color:var(--muted);line-height:1.5;display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden;border-left:2px solid var(--border);padding-left:.8rem}",
                "@media (max-width:1080px){.app-layout{grid-template-columns:minmax(220px,250px) minmax(0,1fr)}.app-context{grid-column:1/-1;position:static;grid-template-columns:repeat(2,minmax(0,1fr))}}",
                "@media (max-width:760px){.app-layout{grid-template-columns:1fr}.app-content{order:1}.app-sidebar{order:2;position:static}",
                ".app-context{order:3;position:static;grid-template-columns:1fr}.app-header{flex-direction:column;align-items:start;padding:1.2rem 0;margin-bottom:1.5rem}",
                ".app-shell{padding:0 1.25rem}}"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{load_custom_theme, write_stylesheets};
    use crate::config::{RenderStylesConfig, TemboConfig, ThemeConfig};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[test]
    fn writes_builtin_theme_assets_and_template() {
        let output = tempdir().expect("output tempdir");

        let assets = write_stylesheets(output.path(), output.path(), &TemboConfig::default())
            .expect("theme");

        assert!(output.path().join("_tembo/theme-paper.css").exists());
        assert_eq!(assets.theme_path, PathBuf::from("_tembo/theme-paper.css"));
    }

    #[test]
    fn loads_custom_theme_directory_with_optional_template() {
        let output = tempdir().expect("output tempdir");
        let theme = tempdir().expect("theme tempdir");
        fs::create_dir_all(theme.path().join("static/css")).expect("static css dir");
        fs::create_dir_all(theme.path().join("layouts")).expect("layouts dir");
        fs::write(
            theme.path().join("static/css/main.css"),
            "body{background:salmon}",
        )
        .expect("css");
        fs::write(
            theme.path().join("layouts/page.html"),
            "<html><head>{{stylesheet_links}}</head><body>{{body}}</body></html>",
        )
        .expect("template");
        fs::create_dir_all(theme.path().join("assets")).expect("assets dir");
        fs::write(theme.path().join("assets/font.woff2"), b"font").expect("asset");

        let theme_path = load_custom_theme(output.path(), theme.path()).expect("custom theme");

        assert_eq!(
            theme_path,
            PathBuf::from("_tembo/theme/static/css/main.css")
        );
        assert!(
            output
                .path()
                .join("_tembo/theme/static/css/main.css")
                .exists()
        );
        assert!(
            output
                .path()
                .join("_tembo/theme/assets/font.woff2")
                .exists()
        );
        assert!(
            !output
                .path()
                .join("_tembo/theme/layouts/page.html")
                .exists()
        );
    }

    #[test]
    fn custom_theme_directory_overrides_builtin_selection() {
        let output = tempdir().expect("output tempdir");
        let theme = tempdir().expect("theme tempdir");
        fs::create_dir_all(theme.path().join("static/css")).expect("static css");
        fs::write(
            theme.path().join("static/css/main.css"),
            "body{background:salmon}",
        )
        .expect("css");

        let config = TemboConfig {
            theme: ThemeConfig {
                name: "paper".to_string(),
            },
            render: RenderStylesConfig {
                theme_dir: Some(theme.path().to_path_buf()),
                custom_css: None,
            },
            ..TemboConfig::default()
        };

        let assets = write_stylesheets(output.path(), output.path(), &config).expect("theme");

        assert_eq!(
            assets.theme_path,
            PathBuf::from("_tembo/theme/static/css/main.css")
        );
        assert!(!output.path().join("_tembo/theme-midnight.css").exists());
    }

    #[test]
    fn errors_clearly_when_custom_stylesheet_is_missing() {
        let output = tempdir().expect("output tempdir");
        let root = tempdir().expect("root tempdir");
        let missing_css = root.path().join(".tembo/site-overrides.css");

        let config = TemboConfig {
            render: RenderStylesConfig {
                theme_dir: None,
                custom_css: Some(missing_css.clone()),
            },
            ..TemboConfig::default()
        };

        let error =
            write_stylesheets(root.path(), output.path(), &config).expect_err("missing css");

        assert!(error.to_string().contains("configured custom stylesheet"));
        assert!(
            error
                .to_string()
                .contains(missing_css.to_string_lossy().as_ref())
        );
    }
}
