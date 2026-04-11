use crate::domain::VaultIndex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub entity_type: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
}

pub fn generate_graph_data(
    index: &VaultIndex,
    note_output_paths: &BTreeMap<String, PathBuf>,
) -> GraphData {
    let nodes = index
        .nodes
        .iter()
        .map(|node| {
            let url = note_output_paths
                .get(&node.path)
                .map(|p| p.to_string_lossy().replace('\\', "/"));
            GraphNode {
                id: node.path.clone(),
                title: node.title.clone(),
                entity_type: node.entity_type.as_str().to_string(),
                url,
            }
        })
        .collect();

    let edges = index
        .edges
        .iter()
        .filter(|edge| !edge.is_broken && !edge.ambiguous)
        .filter_map(|edge| {
            Some(GraphEdge {
                source: edge.source_path.clone(),
                target: edge.target_path.clone()?,
            })
        })
        .collect();

    GraphData { nodes, edges }
}
