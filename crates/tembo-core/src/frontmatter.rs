use crate::domain::EntityType;
use chrono::{Datelike, NaiveDate};
use serde_yaml::{Mapping, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub(crate) struct FrontmatterData {
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub date_days_since_epoch: Option<i32>,
    pub entity_type: Option<EntityType>,
    pub metadata: BTreeMap<String, String>,
}

pub(crate) fn parse_markdown_frontmatter(
    raw: &str,
) -> std::result::Result<(FrontmatterData, &str), serde_yaml::Error> {
    let Some(remainder) = raw.strip_prefix("---\n") else {
        return Ok((FrontmatterData::default(), raw));
    };
    let Some((yaml_block, body)) = remainder.split_once("\n---\n") else {
        return Ok((FrontmatterData::default(), raw));
    };
    let mapping = serde_yaml::from_str::<Mapping>(yaml_block)?;
    Ok((mapping_to_frontmatter(mapping), body))
}

fn mapping_to_frontmatter(mapping: Mapping) -> FrontmatterData {
    let mut data = FrontmatterData::default();

    for (key, value) in mapping {
        let Some(key) = key.as_str() else {
            continue;
        };
        match key {
            "title" => data.title = scalar_to_string(&value),
            "tags" => data.tags = value_to_vec(&value),
            "aliases" => data.aliases = value_to_vec(&value),
            "date" => {
                data.date_days_since_epoch = scalar_to_string(&value)
                    .and_then(|raw| NaiveDate::parse_from_str(&raw, "%Y-%m-%d").ok())
                    .map(|date| date.num_days_from_ce() - 719_163);
            }
            "entity_type" | "type" => {
                data.entity_type = scalar_to_string(&value).and_then(|raw| match raw.as_str() {
                    "Note" | "note" => Some(EntityType::Note),
                    "Entity" | "entity" => Some(EntityType::Entity),
                    "Model" | "model" => Some(EntityType::Model),
                    "Asset" | "asset" => Some(EntityType::Asset),
                    _ => None,
                });
            }
            _ => {
                if let Some(rendered) = yaml_value_to_string(&value) {
                    data.metadata.insert(key.to_string(), rendered);
                }
            }
        }
    }

    data
}

fn value_to_vec(value: &Value) -> Vec<String> {
    match value {
        Value::Sequence(items) => items.iter().filter_map(scalar_to_string).collect(),
        _ => scalar_to_string(value).into_iter().collect(),
    }
}

fn scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn yaml_value_to_string(value: &Value) -> Option<String> {
    scalar_to_string(value).or_else(|| serde_json::to_string(value).ok())
}

#[cfg(test)]
mod tests {
    use super::parse_markdown_frontmatter;

    #[test]
    fn parses_typed_frontmatter_fields() {
        let raw = "---\ntitle: Alpha\ntags: [rust, graph]\naliases:\n  - A\n  - First\ndate: 2026-04-10\ntype: entity\nowner: docs\n---\nbody";
        let (fm, body) = parse_markdown_frontmatter(raw).expect("frontmatter should parse");

        assert_eq!(body, "body");
        assert_eq!(fm.title.as_deref(), Some("Alpha"));
        assert_eq!(fm.tags, vec!["rust", "graph"]);
        assert_eq!(fm.aliases, vec!["A", "First"]);
        assert_eq!(fm.metadata.get("owner").map(String::as_str), Some("docs"));
        assert!(fm.date_days_since_epoch.is_some());
    }
}
