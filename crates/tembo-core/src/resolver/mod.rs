mod cycles;
pub(crate) mod lookup;

use crate::diagnostics::BuildDiagnostic;
use crate::domain::{EdgeRow, EntityType, NodeRow};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn build_edges(nodes: &[NodeRow]) -> (Vec<EdgeRow>, Vec<BuildDiagnostic>) {
    let mut by_path = BTreeMap::<String, String>::new();
    let mut by_lookup = BTreeMap::<String, BTreeSet<String>>::new();
    let mut node_types = BTreeMap::<String, EntityType>::new();

    for node in nodes {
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
        node_types.insert(node.path.clone(), node.entity_type);
    }

    let mut edges = Vec::new();
    let mut diagnostics = Vec::new();

    for node in nodes {
        for (raw_target, context) in &node.references {
            let normalized = lookup::normalize_lookup(raw_target);
            let candidates = if let Some(path_match) = by_path.get(&normalized) {
                BTreeSet::from([path_match.clone()])
            } else {
                by_lookup.get(&normalized).cloned().unwrap_or_default()
            };

            match candidates.len() {
                0 => {
                    diagnostics.push(BuildDiagnostic::broken_link(
                        node.path.clone(),
                        raw_target.clone(),
                    ));
                    edges.push(EdgeRow {
                        source_path: node.path.clone(),
                        target_path: None,
                        raw_target: raw_target.clone(),
                        context: context.clone(),
                        link_type: "wikilink".to_string(),
                        is_broken: true,
                        ambiguous: false,
                    });
                }
                1 => {
                    edges.push(EdgeRow {
                        source_path: node.path.clone(),
                        target_path: candidates.iter().next().cloned(),
                        raw_target: raw_target.clone(),
                        context: context.clone(),
                        link_type: "wikilink".to_string(),
                        is_broken: false,
                        ambiguous: false,
                    });
                }
                _ => {
                    diagnostics.push(BuildDiagnostic::ambiguous_link(
                        node.path.clone(),
                        raw_target.clone(),
                        candidates.len(),
                    ));
                    edges.push(EdgeRow {
                        source_path: node.path.clone(),
                        target_path: None,
                        raw_target: raw_target.clone(),
                        context: context.clone(),
                        link_type: "wikilink".to_string(),
                        is_broken: false,
                        ambiguous: true,
                    });
                }
            }
        }
    }

    diagnostics.extend(cycles::detect_cycles(&edges, &node_types));

    (edges, diagnostics)
}

#[cfg(test)]
mod tests {
    use super::build_edges;
    use crate::diagnostics::DiagnosticKind;
    use crate::domain::{EntityType, NodeRow};
    use std::collections::BTreeMap;

    fn node(path: &str, title: &str, aliases: &[&str], references: &[&str]) -> NodeRow {
        NodeRow {
            path: path.to_string(),
            title: title.to_string(),
            mime_type: "text/markdown".to_string(),
            entity_type: EntityType::Note,
            content_hash: "hash".to_string(),
            tags: Vec::new(),
            aliases: aliases.iter().map(|value| value.to_string()).collect(),
            date_days_since_epoch: None,
            metadata: BTreeMap::new(),
            references: references
                .iter()
                .map(|value| (value.to_string(), None))
                .collect(),
            content_raw: None,
        }
    }

    #[test]
    fn resolves_unique_targets_and_reports_ambiguity() {
        let nodes = vec![
            node("notes/alpha.md", "Alpha", &[], &["Beta", "Shared"]),
            node("notes/beta.md", "Beta", &[], &[]),
            node("notes/shared.md", "Shared", &[], &[]),
            node("archive/shared.md", "Shared", &[], &[]),
        ];

        let (edges, diagnostics) = build_edges(&nodes);

        assert_eq!(edges.len(), 2);
        assert_eq!(edges[0].target_path.as_deref(), Some("notes/beta.md"));
        assert!(edges[1].ambiguous);
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn exact_path_match_wins_before_title_alias_lookup() {
        let nodes = vec![
            node("notes/alpha.md", "Alpha", &[], &["folder/shared"]),
            node("folder/shared.md", "Shared", &[], &[]),
            node("archive/other.md", "folder/shared", &[], &[]),
        ];

        let (edges, diagnostics) = build_edges(&nodes);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].target_path.as_deref(), Some("folder/shared.md"));
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn reports_cycle_diagnostics_for_resolved_components() {
        let nodes = vec![
            node("alpha.md", "Alpha", &[], &["Beta"]),
            node("beta.md", "Beta", &[], &["Gamma"]),
            node("gamma.md", "Gamma", &[], &["Alpha"]),
        ];

        let (_edges, diagnostics) = build_edges(&nodes);

        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].kind, DiagnosticKind::CycleDetected);
        assert!(diagnostics[0].message.contains("alpha.md"));
        assert!(diagnostics[0].message.contains("beta.md"));
        assert!(diagnostics[0].message.contains("gamma.md"));
    }
}
