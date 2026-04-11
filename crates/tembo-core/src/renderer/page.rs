use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BacklinkEntry {
    pub(crate) title: String,
    pub(crate) href: String,
    pub(crate) context: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SiteNavEntry {
    pub(crate) title: String,
    pub(crate) href: Option<String>,
    pub(crate) is_current: bool,
    pub(crate) is_expanded: bool,
    pub(crate) children: Vec<SiteNavEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BreadcrumbEntry {
    pub(crate) label: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TocEntry {
    pub(crate) level: u8,
    pub(crate) title: String,
    pub(crate) href: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PageTemplateData {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) entity_type: String,
    pub(crate) body_html: String,
    pub(crate) breadcrumbs: Vec<BreadcrumbEntry>,
    pub(crate) breadcrumbs_html: String,
    pub(crate) toc: Vec<TocEntry>,
    pub(crate) toc_html: String,
    pub(crate) backlinks: Vec<BacklinkEntry>,
    pub(crate) backlinks_html: String,
    pub(crate) site_nav: Vec<SiteNavEntry>,
    pub(crate) site_nav_html: String,
    pub(crate) stylesheet_hrefs: Vec<String>,
    pub(crate) stylesheet_links_html: String,
    pub(crate) is_home: bool,
}

pub(crate) fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn render_stylesheet_links(stylesheet_hrefs: &[String]) -> String {
    stylesheet_hrefs
        .iter()
        .map(|href| format!("<link rel=\"stylesheet\" href=\"{}\">", escape_html(href)))
        .collect::<Vec<_>>()
        .join("")
}

pub(crate) fn render_breadcrumbs(breadcrumbs: &[BreadcrumbEntry]) -> String {
    if breadcrumbs.is_empty() {
        return String::new();
    }

    let items = breadcrumbs
        .iter()
        .map(|entry| format!("<li>{}</li>", escape_html(&entry.label)))
        .collect::<Vec<_>>()
        .join("");

    format!("<ol class=\"breadcrumbs\">{items}</ol>")
}

pub(crate) fn render_toc(toc: &[TocEntry]) -> String {
    if toc.is_empty() {
        return String::new();
    }

    let items = toc
        .iter()
        .map(|entry| {
            format!(
                "<li class=\"toc-level-{}\"><a href=\"{}\">{}</a></li>",
                entry.level,
                escape_html(&entry.href),
                escape_html(&entry.title)
            )
        })
        .collect::<Vec<_>>()
        .join("");

    format!("<nav class=\"toc\"><h2>On This Page</h2><ul>{items}</ul></nav>")
}

pub(crate) fn render_backlinks(backlinks: &[BacklinkEntry]) -> String {
    if backlinks.is_empty() {
        return String::new();
    }

    let items = backlinks
        .iter()
        .map(|entry| {
            let context_html = entry
                .context
                .as_ref()
                .map(|snippet| {
                    format!("<p class=\"backlink-context\">{}</p>", escape_html(snippet))
                })
                .unwrap_or_default();
            format!(
                "<li><a href=\"{}\">{}</a>{}</li>",
                escape_html(&entry.href),
                escape_html(&entry.title),
                context_html
            )
        })
        .collect::<Vec<_>>()
        .join("");

    format!(
        "<section class=\"backlinks\"><h2>Backlinks</h2><ul>{}</ul></section>",
        items
    )
}

pub(crate) fn render_site_nav(site_nav: &[SiteNavEntry]) -> String {
    if site_nav.is_empty() {
        return String::new();
    }

    format!(
        "<nav class=\"site-nav\"><h2>Pages</h2><ul>{}</ul></nav>",
        render_site_nav_items(site_nav)
    )
}

fn render_site_nav_items(site_nav: &[SiteNavEntry]) -> String {
    site_nav
        .iter()
        .map(render_site_nav_item)
        .collect::<Vec<_>>()
        .join("")
}

fn render_site_nav_item(entry: &SiteNavEntry) -> String {
    let label = if entry.is_current {
        format!(
            "<strong aria-current=\"page\">{}</strong>",
            escape_html(&entry.title)
        )
    } else if let Some(href) = entry.href.as_ref() {
        format!(
            "<a href=\"{}\">{}</a>",
            escape_html(href),
            escape_html(&entry.title)
        )
    } else {
        format!(
            "<span class=\"site-nav-folder\">{}</span>",
            escape_html(&entry.title)
        )
    };

    if entry.children.is_empty() {
        return format!("<li>{label}</li>");
    }

    let children = render_site_nav_items(&entry.children);
    let open = if entry.is_expanded { " open" } else { "" };
    format!("<li><details{open}><summary>{label}</summary><ul>{children}</ul></details></li>")
}
