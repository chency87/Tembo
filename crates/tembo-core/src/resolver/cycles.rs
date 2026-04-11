use crate::diagnostics::BuildDiagnostic;
use crate::domain::{EdgeRow, EntityType};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn detect_cycles(
    edges: &[EdgeRow],
    node_types: &BTreeMap<String, EntityType>,
) -> Vec<BuildDiagnostic> {
    let mut adjacency = BTreeMap::<String, Vec<String>>::new();

    for (path, entity_type) in node_types {
        if *entity_type != EntityType::Asset {
            adjacency.entry(path.clone()).or_default();
        }
    }

    for edge in edges {
        let Some(target_path) = edge.target_path.as_ref() else {
            continue;
        };
        if edge.is_broken || edge.ambiguous {
            continue;
        }

        let Some(source_type) = node_types.get(&edge.source_path) else {
            continue;
        };
        let Some(target_type) = node_types.get(target_path) else {
            continue;
        };
        if *source_type == EntityType::Asset || *target_type == EntityType::Asset {
            continue;
        }

        adjacency
            .entry(edge.source_path.clone())
            .or_default()
            .push(target_path.clone());
    }

    for targets in adjacency.values_mut() {
        targets.sort();
        targets.dedup();
    }

    let mut state = TarjanState::default();
    let keys = adjacency.keys().cloned().collect::<Vec<_>>();
    for node in keys {
        if !state.indices.contains_key(&node) {
            strong_connect(node, &adjacency, &mut state);
        }
    }

    state
        .components
        .into_iter()
        .filter_map(|component| diagnostic_for_component(component, &adjacency))
        .collect()
}

fn diagnostic_for_component(
    mut component: Vec<String>,
    adjacency: &BTreeMap<String, Vec<String>>,
) -> Option<BuildDiagnostic> {
    component.sort();

    let is_cycle = if component.len() > 1 {
        true
    } else {
        let node = component.first()?;
        adjacency
            .get(node)
            .map(|targets| targets.iter().any(|target| target == node))
            .unwrap_or(false)
    };

    if !is_cycle {
        return None;
    }

    let source_path = component.first()?.clone();
    let cycle_paths = if component.len() == 1 {
        vec![source_path.clone(), source_path.clone()]
    } else {
        let mut chain = component.clone();
        chain.push(source_path.clone());
        chain
    };

    Some(BuildDiagnostic::cycle_detected(source_path, &cycle_paths))
}

#[derive(Default)]
struct TarjanState {
    index: usize,
    indices: BTreeMap<String, usize>,
    low_links: BTreeMap<String, usize>,
    stack: Vec<String>,
    on_stack: BTreeSet<String>,
    components: Vec<Vec<String>>,
}

fn strong_connect(
    node: String,
    adjacency: &BTreeMap<String, Vec<String>>,
    state: &mut TarjanState,
) {
    let current_index = state.index;
    state.index += 1;
    state.indices.insert(node.clone(), current_index);
    state.low_links.insert(node.clone(), current_index);
    state.stack.push(node.clone());
    state.on_stack.insert(node.clone());

    for neighbor in adjacency.get(&node).into_iter().flatten() {
        if !state.indices.contains_key(neighbor) {
            strong_connect(neighbor.clone(), adjacency, state);
            let neighbor_low = state.low_links[neighbor];
            if let Some(low_link) = state.low_links.get_mut(&node) {
                *low_link = (*low_link).min(neighbor_low);
            }
        } else if state.on_stack.contains(neighbor) {
            let neighbor_index = state.indices[neighbor];
            if let Some(low_link) = state.low_links.get_mut(&node) {
                *low_link = (*low_link).min(neighbor_index);
            }
        }
    }

    if state.indices[&node] == state.low_links[&node] {
        let mut component = Vec::new();
        while let Some(stack_node) = state.stack.pop() {
            state.on_stack.remove(&stack_node);
            component.push(stack_node.clone());
            if stack_node == node {
                break;
            }
        }
        state.components.push(component);
    }
}
