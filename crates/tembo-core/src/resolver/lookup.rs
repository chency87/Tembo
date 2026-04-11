use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn register_lookup(
    index: &mut BTreeMap<String, BTreeSet<String>>,
    key: impl AsRef<str>,
    path: &str,
) {
    let normalized = normalize_lookup(key.as_ref());
    if !normalized.is_empty() {
        index
            .entry(normalized)
            .or_default()
            .insert(path.to_string());
    }
}

pub(crate) fn normalize_lookup(value: &str) -> String {
    value.trim().trim_matches('/').to_ascii_lowercase()
}

pub(crate) fn stem_lookup(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or(path);
    last.rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or_else(|| last.to_string())
}

pub(crate) fn path_without_extension(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or_else(|| path.to_string())
}
