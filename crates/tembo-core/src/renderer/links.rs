use crate::config::TemboConfig;
use crate::domain::{EdgeRow, NodeRow};
use crate::markdown;
use crate::renderer::page::escape_html;
use crate::renderer::paths::relative_href;
use crate::renderer::templates::TemplateCatalog;
use crate::resolver::lookup;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub(crate) struct NoteLinkIndex {
    by_path: BTreeMap<String, String>,
    by_lookup: BTreeMap<String, BTreeSet<String>>,
}

pub(crate) struct RenderedNoteBody {
    pub(crate) body_html: String,
    pub(crate) toc: Vec<HeadingEntry>,
}

pub(crate) struct HeadingEntry {
    pub(crate) level: u8,
    pub(crate) title: String,
    pub(crate) slug: String,
}

pub(crate) fn render_note_body(
    node: &NodeRow,
    edges: &[EdgeRow],
    link_index: &NoteLinkIndex,
    note_output_paths: &BTreeMap<String, PathBuf>,
    current_output_path: &Path,
    templates: &TemplateCatalog,
    config: &TemboConfig,
) -> RenderedNoteBody {
    let body = node.content_raw.as_deref().unwrap_or_default();
    let shortcode_expanded = expand_shortcodes(body, templates);
    let transformed = transform_wikilinks(
        node,
        &shortcode_expanded,
        edges,
        note_output_paths,
        current_output_path,
        templates,
    );
    let headings = extract_heading_entries(&transformed);
    let parser = Parser::new_ext(&transformed, markdown_options(config)).map(|event| {
        rewrite_markdown_link_event(
            event,
            &node.path,
            link_index,
            note_output_paths,
            current_output_path,
        )
    });
    let mut html_output = String::new();
    html::push_html(&mut html_output, parser);
    html_output = inject_heading_ids(html_output, &headings, templates);
    if templates.has_hook("link") {
        html_output = apply_link_hook(html_output, templates);
    }
    if templates.has_hook("image") {
        html_output = apply_image_hook(html_output, templates);
    }
    if templates.has_hook("codeblock") {
        html_output = apply_codeblock_hook(html_output, templates);
    }

    RenderedNoteBody {
        body_html: html_output,
        toc: headings
            .into_iter()
            .filter(|entry| entry.level >= 2)
            .collect(),
    }
}

pub(crate) fn build_note_link_index(nodes: &[NodeRow]) -> NoteLinkIndex {
    let mut by_path = BTreeMap::<String, String>::new();
    let mut by_lookup = BTreeMap::<String, BTreeSet<String>>::new();

    for node in nodes.iter().filter(|node| node.content_raw.is_some()) {
        by_path.insert(lookup::normalize_lookup(&node.path), node.path.clone());
        by_path.insert(
            lookup::normalize_lookup(&lookup::path_without_extension(&node.path)),
            node.path.clone(),
        );
        lookup::register_lookup(&mut by_lookup, lookup::stem_lookup(&node.path), &node.path);
        lookup::register_lookup(&mut by_lookup, &node.title, &node.path);
        for alias in &node.aliases {
            lookup::register_lookup(&mut by_lookup, alias, &node.path);
        }
    }

    NoteLinkIndex { by_path, by_lookup }
}

pub(crate) fn build_backlinks(edges: &[EdgeRow]) -> BTreeMap<&str, Vec<(String, Option<String>)>> {
    let mut backlinks = BTreeMap::<&str, Vec<(String, Option<String>)>>::new();
    for edge in edges {
        let Some(target_path) = edge.target_path.as_deref() else {
            continue;
        };
        if edge.is_broken || edge.ambiguous {
            continue;
        }
        backlinks
            .entry(target_path)
            .or_default()
            .push((edge.source_path.clone(), edge.context.clone()));
    }

    for sources in backlinks.values_mut() {
        sources.sort_by(|a, b| a.0.cmp(&b.0));
        sources.dedup_by(|a, b| a.0 == b.0);
    }

    backlinks
}

fn transform_wikilinks(
    node: &NodeRow,
    markdown_body: &str,
    edges: &[EdgeRow],
    note_output_paths: &BTreeMap<String, PathBuf>,
    current_output_path: &Path,
    templates: &TemplateCatalog,
) -> String {
    let source_edges = edges
        .iter()
        .filter(|edge| edge.source_path == node.path)
        .collect::<Vec<_>>();
    let mut edge_index = 0usize;
    let pattern = markdown::wikilink_pattern();
    let mut transformed = String::with_capacity(markdown_body.len() + 32);
    let mut last_end = 0usize;

    for captures in pattern.captures_iter(markdown_body) {
        let Some(matched) = captures.get(0) else {
            continue;
        };
        transformed.push_str(&markdown_body[last_end..matched.start()]);
        let raw_value = captures
            .get(1)
            .or_else(|| captures.get(2))
            .map(|value| value.as_str())
            .unwrap_or_default();
        let normalized_target = markdown::normalize_raw_target(raw_value);
        let label = markdown::wikilink_label(raw_value);
        let is_embed = captures.get(1).is_some();
        let edge = source_edges
            .get(edge_index)
            .copied()
            .filter(|edge| edge.raw_target == normalized_target);
        edge_index += 1;

        transformed.push_str(&render_link_markup(
            label.as_str(),
            raw_value,
            edge,
            note_output_paths,
            current_output_path,
            is_embed,
            templates,
        ));
        last_end = matched.end();
    }

    transformed.push_str(&markdown_body[last_end..]);
    transformed
}

fn render_link_markup(
    label: &str,
    raw_value: &str,
    edge: Option<&EdgeRow>,
    note_output_paths: &BTreeMap<String, PathBuf>,
    current_output_path: &Path,
    is_embed: bool,
    templates: &TemplateCatalog,
) -> String {
    if !templates.has_hook("wikilink") {
        let Some(edge) = edge else {
            return broken_link_markup(label, raw_value, is_embed, templates);
        };
        let Some(target_path) = edge.target_path.as_ref() else {
            return broken_link_markup(label, raw_value, is_embed, templates);
        };

        let target_relative = if let Some(note_output_path) = note_output_paths.get(target_path) {
            relative_href(current_output_path, note_output_path)
        } else {
            relative_href(current_output_path, Path::new(target_path))
        };

        let escaped_href = escape_html(&target_relative);
        let escaped_label = escape_html(label);
        return if is_embed {
            if is_image_path(target_path) {
                format!(
                    "<img src=\"{}\" alt=\"{}\" class=\"wikilink-embed\" />",
                    escaped_href, escaped_label
                )
            } else {
                format!(
                    "<a href=\"{}\" class=\"wikilink-embed\">{}</a>",
                    escaped_href, escaped_label
                )
            }
        } else {
            format!("<a href=\"{}\">{}</a>", escaped_href, escaped_label)
        };
    }

    let Some(edge) = edge else {
        return broken_link_markup(label, raw_value, is_embed, templates);
    };
    let Some(target_path) = edge.target_path.as_ref() else {
        return broken_link_markup(label, raw_value, is_embed, templates);
    };

    let target_relative = if let Some(note_output_path) = note_output_paths.get(target_path) {
        relative_href(current_output_path, note_output_path)
    } else {
        relative_href(current_output_path, Path::new(target_path))
    };

    templates
        .render_hook(
            "wikilink",
            &WikilinkHookContext {
                destination: target_relative.clone(),
                label: label.to_string(),
                raw_target: raw_value.to_string(),
                is_embed,
                is_image: is_image_path(target_path),
                is_broken: false,
            },
        )
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            let escaped_href = escape_html(&target_relative);
            let escaped_label = escape_html(label);
            if is_embed {
                if is_image_path(target_path) {
                    format!(
                        "<img src=\"{}\" alt=\"{}\" class=\"wikilink-embed\" />",
                        escaped_href, escaped_label
                    )
                } else {
                    format!(
                        "<a href=\"{}\" class=\"wikilink-embed\">{}</a>",
                        escaped_href, escaped_label
                    )
                }
            } else {
                format!("<a href=\"{}\">{}</a>", escaped_href, escaped_label)
            }
        })
}

fn broken_link_markup(
    label: &str,
    raw_value: &str,
    is_embed: bool,
    templates: &TemplateCatalog,
) -> String {
    if !templates.has_hook("wikilink") {
        let class_name = if is_embed {
            "broken-link wikilink-embed"
        } else {
            "broken-link"
        };
        return format!(
            "<span class=\"{}\" data-target=\"{}\">{}</span>",
            class_name,
            escape_html(raw_value),
            escape_html(label)
        );
    }

    templates
        .render_hook(
            "wikilink",
            &WikilinkHookContext {
                destination: String::new(),
                label: label.to_string(),
                raw_target: raw_value.to_string(),
                is_embed,
                is_image: false,
                is_broken: true,
            },
        )
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            let class_name = if is_embed {
                "broken-link wikilink-embed"
            } else {
                "broken-link"
            };
            format!(
                "<span class=\"{}\" data-target=\"{}\">{}</span>",
                class_name,
                escape_html(raw_value),
                escape_html(label)
            )
        })
}

fn is_image_path(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg"
    )
}

fn rewrite_markdown_link_event(
    event: Event<'_>,
    source_path: &str,
    link_index: &NoteLinkIndex,
    note_output_paths: &BTreeMap<String, PathBuf>,
    current_output_path: &Path,
) -> Event<'static> {
    match event {
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Link {
            link_type,
            dest_url: rewrite_destination(
                source_path,
                dest_url.as_ref(),
                false,
                link_index,
                note_output_paths,
                current_output_path,
            )
            .into(),
            title: title.into_static(),
            id: id.into_static(),
        }),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Image {
            link_type,
            dest_url: rewrite_destination(
                source_path,
                dest_url.as_ref(),
                true,
                link_index,
                note_output_paths,
                current_output_path,
            )
            .into(),
            title: title.into_static(),
            id: id.into_static(),
        }),
        Event::Start(other) => Event::Start(other.into_static()),
        Event::End(tag) => Event::End(tag),
        other => other.into_static(),
    }
}

fn rewrite_destination(
    source_path: &str,
    dest_url: &str,
    is_image: bool,
    link_index: &NoteLinkIndex,
    note_output_paths: &BTreeMap<String, PathBuf>,
    current_output_path: &Path,
) -> String {
    if !should_rewrite_destination(dest_url) {
        return dest_url.to_string();
    }

    let (path_part, suffix) = split_destination_suffix(dest_url);
    let resolved = if let Some(path_match) = resolve_relative_candidate(source_path, path_part)
        .and_then(|candidate| {
            link_index
                .by_path
                .get(&lookup::normalize_lookup(&candidate))
                .cloned()
        }) {
        Some(path_match)
    } else {
        resolve_lookup_candidate(path_part, link_index)
    };

    let Some(target_path) = resolved else {
        return dest_url.to_string();
    };

    let target_relative = if let Some(note_output_path) = note_output_paths.get(&target_path) {
        relative_href(current_output_path, note_output_path)
    } else if is_image {
        relative_href(current_output_path, Path::new(&target_path))
    } else {
        return dest_url.to_string();
    };

    format!("{target_relative}{suffix}")
}

fn should_rewrite_destination(dest_url: &str) -> bool {
    !dest_url.is_empty()
        && !dest_url.starts_with('#')
        && !dest_url.starts_with('/')
        && !matches!(
            LinkTypeHint::from(dest_url),
            LinkTypeHint::External | LinkTypeHint::Data
        )
}

fn split_destination_suffix(dest_url: &str) -> (&str, &str) {
    match dest_url.find(['#', '?']) {
        Some(index) => (&dest_url[..index], &dest_url[index..]),
        None => (dest_url, ""),
    }
}

fn resolve_relative_candidate(source_path: &str, raw_target: &str) -> Option<String> {
    let source_dir = Path::new(source_path)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let joined = source_dir.join(raw_target);
    normalize_relative_path(&joined)
}

fn resolve_lookup_candidate(raw_target: &str, link_index: &NoteLinkIndex) -> Option<String> {
    let normalized = lookup::normalize_lookup(raw_target);
    if let Some(path_match) = link_index.by_path.get(&normalized) {
        return Some(path_match.clone());
    }

    let stem = Path::new(raw_target)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(raw_target);
    let normalized_stem = lookup::normalize_lookup(stem);
    let candidates = link_index.by_lookup.get(&normalized_stem)?;
    if candidates.len() == 1 {
        candidates.iter().next().cloned()
    } else {
        None
    }
}

fn normalize_relative_path(path: &Path) -> Option<String> {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::Normal(value) => normalized.push(value),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    Some(normalized.to_string_lossy().replace('\\', "/"))
}

enum LinkTypeHint {
    External,
    Data,
    Relative,
}

impl From<&str> for LinkTypeHint {
    fn from(value: &str) -> Self {
        if value.starts_with("data:") {
            Self::Data
        } else if value.contains("://") || value.starts_with("mailto:") {
            Self::External
        } else {
            Self::Relative
        }
    }
}

fn extract_heading_entries(markdown_body: &str) -> Vec<HeadingEntry> {
    let parser = Parser::new_ext(markdown_body, Options::all());
    let mut headings = Vec::new();
    let mut current_level: Option<HeadingLevel> = None;
    let mut current_text = String::new();
    let mut slug_counts = BTreeMap::<String, usize>::new();

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current_level = Some(level);
                current_text.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = current_level.take() {
                    let title = current_text.trim().to_string();
                    if !title.is_empty() {
                        let slug = unique_slug(&title, &mut slug_counts);
                        headings.push(HeadingEntry {
                            level: heading_level_number(level),
                            title,
                            slug,
                        });
                    }
                }
                current_text.clear();
            }
            Event::Text(text) | Event::Code(text) => {
                if current_level.is_some() {
                    current_text.push_str(text.as_ref());
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if current_level.is_some() {
                    current_text.push(' ');
                }
            }
            _ => {}
        }
    }

    headings
}

fn inject_heading_ids(
    mut body_html: String,
    headings: &[HeadingEntry],
    templates: &TemplateCatalog,
) -> String {
    if !templates.has_hook("heading") {
        let mut search_start = 0usize;

        for heading in headings {
            let needle = format!("<h{}", heading.level);
            let Some(relative_start) = body_html[search_start..].find(&needle) else {
                break;
            };
            let start = search_start + relative_start;
            let Some(relative_end) = body_html[start..].find('>') else {
                break;
            };
            let end = start + relative_end;
            body_html.insert_str(end, &format!(" id=\"{}\"", escape_html(&heading.slug)));
            search_start = end + heading.slug.len() + 6;
        }

        return body_html;
    }

    let mut search_start = 0usize;

    for heading in headings {
        let needle = format!("<h{}", heading.level);
        let Some(relative_start) = body_html[search_start..].find(&needle) else {
            break;
        };
        let start = search_start + relative_start;
        let Some(relative_end) = body_html[start..].find('>') else {
            break;
        };
        let end = start + relative_end;
        let Some(close_relative_start) =
            body_html[end + 1..].find(&format!("</h{}>", heading.level))
        else {
            break;
        };
        let content_start = end + 1;
        let content_end = end + 1 + close_relative_start;
        let heading_inner = body_html[content_start..content_end].to_string();
        let replacement = templates
            .render_hook(
                "heading",
                &HeadingHookContext {
                    level: heading.level,
                    id: heading.slug.clone(),
                    text: heading_inner.clone(),
                },
            )
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                format!(
                    "<h{} id=\"{}\">{}</h{}>",
                    heading.level,
                    escape_html(&heading.slug),
                    heading_inner,
                    heading.level
                )
            });
        body_html.replace_range(
            start..content_end + format!("</h{}>", heading.level).len(),
            &replacement,
        );
        search_start = start + replacement.len();
    }

    body_html
}

fn apply_link_hook(body_html: String, templates: &TemplateCatalog) -> String {
    link_hook_regex()
        .replace_all(&body_html, |captures: &regex::Captures<'_>| {
            let destination = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            let title = captures.get(2).map(|m| m.as_str().to_string());
            let text = captures.get(3).map(|m| m.as_str()).unwrap_or_default();
            templates
                .render_hook(
                    "link",
                    &LinkHookContext {
                        destination: destination.to_string(),
                        title,
                        text: text.to_string(),
                        is_external: matches!(
                            LinkTypeHint::from(destination),
                            LinkTypeHint::External
                        ),
                    },
                )
                .ok()
                .flatten()
                .unwrap_or_else(|| {
                    captures
                        .get(0)
                        .map(|m| m.as_str())
                        .unwrap_or_default()
                        .to_string()
                })
        })
        .into_owned()
}

fn apply_image_hook(body_html: String, templates: &TemplateCatalog) -> String {
    image_hook_regex()
        .replace_all(&body_html, |captures: &regex::Captures<'_>| {
            let destination = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            let alt = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
            let title = captures.get(3).map(|m| m.as_str().to_string());
            templates
                .render_hook(
                    "image",
                    &ImageHookContext {
                        destination: destination.to_string(),
                        alt: alt.to_string(),
                        title,
                    },
                )
                .ok()
                .flatten()
                .unwrap_or_else(|| {
                    captures
                        .get(0)
                        .map(|m| m.as_str())
                        .unwrap_or_default()
                        .to_string()
                })
        })
        .into_owned()
}

fn apply_codeblock_hook(body_html: String, templates: &TemplateCatalog) -> String {
    codeblock_hook_regex()
        .replace_all(&body_html, |captures: &regex::Captures<'_>| {
            let language = captures.get(1).map(|m| m.as_str().to_string());
            let code = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
            templates
                .render_hook(
                    "codeblock",
                    &CodeblockHookContext {
                        language,
                        code: code.to_string(),
                    },
                )
                .ok()
                .flatten()
                .unwrap_or_else(|| {
                    captures
                        .get(0)
                        .map(|m| m.as_str())
                        .unwrap_or_default()
                        .to_string()
                })
        })
        .into_owned()
}

fn expand_shortcodes(markdown_body: &str, templates: &TemplateCatalog) -> String {
    if !templates.has_shortcodes() {
        return markdown_body.to_string();
    }

    let expanded_paired = expand_paired_shortcodes(markdown_body, templates);

    shortcode_self_closing_regex()
        .replace_all(&expanded_paired, |captures: &regex::Captures<'_>| {
            let matched = captures.get(0).map(|m| m.as_str()).unwrap_or_default();
            let name = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            let args =
                parse_shortcode_args(captures.get(2).map(|m| m.as_str()).unwrap_or_default());
            templates
                .render_shortcode(
                    name,
                    &ShortcodeContext {
                        name: name.to_string(),
                        args,
                        inner: String::new(),
                    },
                )
                .ok()
                .flatten()
                .unwrap_or_else(|| matched.to_string())
        })
        .into_owned()
}

fn expand_paired_shortcodes(markdown_body: &str, templates: &TemplateCatalog) -> String {
    let mut output = String::new();
    let mut cursor = 0usize;

    while let Some(relative_start) = markdown_body[cursor..].find("[[sc:") {
        let start = cursor + relative_start;
        output.push_str(&markdown_body[cursor..start]);

        let Some(relative_open_end) = markdown_body[start..].find("]]") else {
            output.push_str(&markdown_body[start..]);
            return output;
        };
        let open_end = start + relative_open_end;
        let tag_content = markdown_body[start + 5..open_end].trim();
        if tag_content.starts_with('/') || tag_content.ends_with('/') {
            output.push_str(&markdown_body[start..open_end + 2]);
            cursor = open_end + 2;
            continue;
        }

        let mut parts = tag_content.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or_default();
        let args_raw = parts.next().unwrap_or_default();
        if name.is_empty() {
            output.push_str(&markdown_body[start..open_end + 2]);
            cursor = open_end + 2;
            continue;
        }

        let closing_marker = format!("[[sc: /{name}]]");
        let mut closing_match = None;
        if let Some(relative_close_start) = markdown_body[open_end + 2..].find(&closing_marker) {
            closing_match = Some(open_end + 2 + relative_close_start);
        }

        let Some(close_start) = closing_match else {
            output.push_str(&markdown_body[start..open_end + 2]);
            cursor = open_end + 2;
            continue;
        };

        let inner = markdown_body[open_end + 2..close_start].trim().to_string();
        let rendered = templates
            .render_shortcode(
                name,
                &ShortcodeContext {
                    name: name.to_string(),
                    args: parse_shortcode_args(args_raw),
                    inner,
                },
            )
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                markdown_body[start..close_start + closing_marker.len()].to_string()
            });
        output.push_str(&rendered);
        cursor = close_start + closing_marker.len();
    }

    output.push_str(&markdown_body[cursor..]);
    output
}

fn parse_shortcode_args(raw: &str) -> BTreeMap<String, String> {
    shortcode_args_regex()
        .captures_iter(raw)
        .filter_map(|captures| {
            Some((
                captures.get(1)?.as_str().to_string(),
                captures.get(2)?.as_str().to_string(),
            ))
        })
        .collect()
}

fn link_hook_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"<a href="([^"]+)"(?: title="([^"]*)")?>(.*?)</a>"#).expect("valid link regex")
    })
}

fn image_hook_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"<img src="([^"]+)" alt="([^"]*)"(?: title="([^"]*)")?\s*/?>"#)
            .expect("valid image regex")
    })
}

fn codeblock_hook_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"(?s)<pre><code(?: class="language-([^"]+)")?>(.*?)</code></pre>"#)
            .expect("valid code regex")
    })
}

fn shortcode_self_closing_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"\[\[sc:\s*([a-zA-Z0-9_-]+)(.*?)/\]\]"#).expect("valid self shortcode regex")
    })
}

fn shortcode_args_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"([a-zA-Z0-9_-]+)\s*=\s*"([^"]*)""#).expect("valid shortcode args regex")
    })
}

fn markdown_options(config: &TemboConfig) -> Options {
    let mut options = Options::empty();
    if config.markup.tables {
        options.insert(Options::ENABLE_TABLES);
    }
    if config.markup.footnotes {
        options.insert(Options::ENABLE_FOOTNOTES);
    }
    if config.markup.strikethrough {
        options.insert(Options::ENABLE_STRIKETHROUGH);
    }
    if config.markup.task_lists {
        options.insert(Options::ENABLE_TASKLISTS);
    }
    if config.markup.heading_attrs {
        options.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    }
    options
}

#[derive(Debug, Serialize)]
struct LinkHookContext {
    destination: String,
    title: Option<String>,
    text: String,
    is_external: bool,
}

#[derive(Debug, Serialize)]
struct ImageHookContext {
    destination: String,
    alt: String,
    title: Option<String>,
}

#[derive(Debug, Serialize)]
struct HeadingHookContext {
    level: u8,
    id: String,
    text: String,
}

#[derive(Debug, Serialize)]
struct CodeblockHookContext {
    language: Option<String>,
    code: String,
}

#[derive(Debug, Serialize)]
struct WikilinkHookContext {
    destination: String,
    label: String,
    raw_target: String,
    is_embed: bool,
    is_image: bool,
    is_broken: bool,
}

#[derive(Debug, Serialize)]
struct ShortcodeContext {
    name: String,
    args: BTreeMap<String, String>,
    inner: String,
}

fn unique_slug(title: &str, slug_counts: &mut BTreeMap<String, usize>) -> String {
    let base = slugify(title);
    let count = slug_counts.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 {
        base
    } else {
        format!("{base}-{}", *count)
    }
}

fn slugify(title: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;

    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }

    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "section".to_string()
    } else {
        trimmed
    }
}

fn heading_level_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}
