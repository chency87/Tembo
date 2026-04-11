use regex::Regex;

pub(crate) fn extract_all_links(markdown: &str) -> Vec<(String, Option<String>)> {
    let mut links = Vec::new();

    // Wikilinks
    let wikilink_pattern = wikilink_pattern();
    for captures in wikilink_pattern.captures_iter(markdown) {
        if let (Some(matched), Some(target_raw)) =
            (captures.get(0), captures.get(1).or_else(|| captures.get(2)))
        {
            let target = normalize_raw_target(target_raw.as_str());
            if !target.is_empty() {
                let start = matched.start();
                let end = matched.end();
                let context_start = start.saturating_sub(70);
                let context_end = std::cmp::min(markdown.len(), end + 70);
                let snippet = markdown[context_start..context_end]
                    .replace('\r', "")
                    .replace('\n', " ")
                    .trim()
                    .to_string();
                links.push((target, Some(snippet)));
            }
        }
    }

    // Standard Markdown links [label](target)
    let standard_link_pattern = Regex::new(r"\[([^\]]+)\]\(([^)]+)\)").expect("regex is valid");
    for captures in standard_link_pattern.captures_iter(markdown) {
        if let Some(matched) = captures.get(0) {
            let target_raw = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
            // Ignore external links
            if target_raw.starts_with("http://")
                || target_raw.starts_with("https://")
                || target_raw.starts_with("mailto:")
            {
                continue;
            }
            let target = normalize_raw_target(target_raw);
            if !target.is_empty() {
                let start = matched.start();
                let end = matched.end();
                let context_start = start.saturating_sub(70);
                let context_end = std::cmp::min(markdown.len(), end + 70);
                let snippet = markdown[context_start..context_end]
                    .replace('\r', "")
                    .replace('\n', " ")
                    .trim()
                    .to_string();
                links.push((target, Some(snippet)));
            }
        }
    }

    links
}

pub(crate) fn normalize_raw_target(raw: &str) -> String {
    let without_alias = raw.split('|').next().unwrap_or(raw);
    let without_anchor = without_alias.split('#').next().unwrap_or(without_alias);
    without_anchor.trim().trim_matches('/').to_string()
}

pub(crate) fn wikilink_pattern() -> Regex {
    Regex::new(r"!\[\[([^\]]+)\]\]|\[\[([^\]]+)\]\]").expect("regex is valid")
}

pub(crate) fn wikilink_label(raw: &str) -> String {
    raw.split('|')
        .nth(1)
        .unwrap_or_else(|| raw.split('#').next().unwrap_or(raw))
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{extract_all_links, normalize_raw_target, wikilink_label};

    #[test]
    fn extracts_normalized_wikilinks() {
        let body =
            "links [[Alpha]] and ![[folder/Beta#Heading|beta]] and [standard link](gamma.md)";
        let links = extract_all_links(body);
        let targets: Vec<String> = links.into_iter().map(|(t, _)| t).collect();
        assert_eq!(targets, vec!["Alpha", "folder/Beta", "gamma.md"]);
    }

    #[test]
    fn keeps_alias_text_for_labels() {
        assert_eq!(wikilink_label("folder/Beta#Heading|beta"), "beta");
        assert_eq!(wikilink_label("folder/Beta#Heading"), "folder/Beta");
        assert_eq!(
            normalize_raw_target("folder/Beta#Heading|beta"),
            "folder/Beta"
        );
    }
}
