use crate::domain::VaultIndex;
use crate::knowledge::{
    DialogueCorpus, DialogueRow, MessageComponentRow, MessageRow, SessionRow, SourceSupportRow,
};

pub(crate) fn project_session_corpus(index: &VaultIndex) -> DialogueCorpus {
    let mut corpus = DialogueCorpus::default();
    let mut session_pages = index
        .nodes
        .iter()
        .filter(|node| node.path.starts_with("sessions/") && node.content_raw.is_some())
        .collect::<Vec<_>>();
    session_pages.sort_by(|left, right| left.path.cmp(&right.path));

    let mut messages_by_session = std::collections::BTreeMap::<String, Vec<MessageRow>>::new();

    for node in &session_pages {
        if !is_session_message_path(&node.path) {
            continue;
        }

        let session_id = session_id_for_path(&node.path, &node.metadata);
        let raw_message_id = message_local_id(&node.path, &node.metadata);
        let message_id = format!("{session_id}::{raw_message_id}");
        let turn_index = node
            .metadata
            .get("turn_index")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or_else(|| infer_turn_index(&raw_message_id));
        let speaker = node
            .metadata
            .get("speaker")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string());
        let role = node
            .metadata
            .get("role")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string());
        let message = MessageRow {
            message_id: message_id.clone(),
            raw_message_id: raw_message_id.clone(),
            dialogue_id: session_id.clone(),
            session_id: session_id.clone(),
            source_path: node.path.clone(),
            turn_index,
            speaker,
            role,
            text: node
                .content_raw
                .clone()
                .unwrap_or_default()
                .trim()
                .to_string(),
            img_urls: Vec::new(),
            blip_caption: None,
            query_text: None,
            timestamp_ts: None,
            metadata_json: serde_json::to_string(&node.metadata)
                .unwrap_or_else(|_| "{}".to_string()),
        };
        messages_by_session
            .entry(session_id.clone())
            .or_default()
            .push(message.clone());

        let entities = metadata_string_list(node.metadata.get("entities"));
        let events = if node.metadata.contains_key("events") {
            metadata_string_list(node.metadata.get("events"))
        } else {
            metadata_string_list(node.metadata.get("event"))
        };
        let event = events.first().cloned();
        let component_type = node.metadata.get("component_type").cloned();
        if !entities.is_empty() || event.is_some() || component_type.is_some() {
            let component_id = format!("{message_id}::component");
            corpus.message_components.push(MessageComponentRow {
                component_id: component_id.clone(),
                message_id: message.message_id.clone(),
                session_id: session_id.clone(),
                dialogue_id: session_id.clone(),
                component_type: component_type.unwrap_or_else(|| "fact".to_string()),
                subject_entity_id: entities.first().cloned(),
                predicate: event.as_ref().map(|_| "event".to_string()),
                object_entity_id: None,
                object_text: event.clone().or_else(|| Some(message.text.clone())),
                normalized_value: event,
                time_span_id: None,
                event_id: None,
                confidence: 1.0,
                state: "validated".to_string(),
                source_span_start: None,
                source_span_end: None,
            });
            corpus.source_support.push(SourceSupportRow {
                support_id: format!("{component_id}::support"),
                target_kind: "component".to_string(),
                target_id: component_id,
                source_kind: "page".to_string(),
                source_id: node.path.clone(),
                support_role: "primary".to_string(),
                weight: 1.0,
            });
        }
    }

    for node in &session_pages {
        if !is_session_index_path(&node.path) {
            continue;
        }
        let session_id = session_id_for_path(&node.path, &node.metadata);
        let mut messages = messages_by_session.remove(&session_id).unwrap_or_default();
        messages.sort_by(|left, right| {
            left.turn_index
                .cmp(&right.turn_index)
                .then(left.message_id.cmp(&right.message_id))
        });
        corpus.messages.extend(messages.clone());
        corpus.sessions.push(SessionRow {
            session_id: session_id.clone(),
            dialogue_id: session_id.clone(),
            session_index: node
                .metadata
                .get("session_index")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(1),
            session_label: node.title.clone(),
            started_at_raw: node.metadata.get("started_at").cloned().unwrap_or_default(),
            started_at_ts: None,
            summary_page_id: Some(node.path.clone()),
            summary_text: Some(
                node.content_raw
                    .clone()
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            )
            .filter(|text| !text.is_empty()),
            message_count: messages.len() as i32,
        });
        corpus.dialogues.push(DialogueRow {
            dialogue_id: session_id.clone(),
            sample_id: session_id.clone(),
            speaker_a: String::new(),
            speaker_b: String::new(),
            source_path: node.path.clone(),
            session_count: 1,
            message_count: messages.len() as i32,
            metadata_json: serde_json::json!({"source": "vault-session"}).to_string(),
        });
    }

    for (session_id, mut messages) in messages_by_session {
        messages.sort_by(|left, right| {
            left.turn_index
                .cmp(&right.turn_index)
                .then(left.message_id.cmp(&right.message_id))
        });
        let message_count = messages.len() as i32;
        corpus.messages.extend(messages);
        corpus.sessions.push(SessionRow {
            session_id: session_id.clone(),
            dialogue_id: session_id.clone(),
            session_index: 1,
            session_label: session_id.clone(),
            started_at_raw: String::new(),
            started_at_ts: None,
            summary_page_id: None,
            summary_text: None,
            message_count,
        });
        corpus.dialogues.push(DialogueRow {
            dialogue_id: session_id.clone(),
            sample_id: session_id.clone(),
            speaker_a: String::new(),
            speaker_b: String::new(),
            source_path: format!("sessions/{session_id}/"),
            session_count: 1,
            message_count,
            metadata_json: serde_json::json!({"source": "vault-session"}).to_string(),
        });
    }

    corpus
}

fn is_session_index_path(path: &str) -> bool {
    path.starts_with("sessions/") && path.ends_with("/index.md")
}

fn is_session_message_path(path: &str) -> bool {
    path.starts_with("sessions/") && path.contains("/messages/") && path.ends_with(".md")
}

fn session_id_for_path(
    path: &str,
    metadata: &std::collections::BTreeMap<String, String>,
) -> String {
    metadata
        .get("session_id")
        .cloned()
        .or_else(|| {
            let mut parts = path.split('/');
            match (parts.next(), parts.next()) {
                (Some("sessions"), Some(session_id)) => Some(session_id.to_string()),
                _ => None,
            }
        })
        .unwrap_or_else(|| "session".to_string())
}

fn message_local_id(path: &str, metadata: &std::collections::BTreeMap<String, String>) -> String {
    metadata.get("message_id").cloned().unwrap_or_else(|| {
        path.rsplit('/')
            .next()
            .unwrap_or("message.md")
            .trim_end_matches(".md")
            .to_string()
    })
}

fn infer_turn_index(raw_message_id: &str) -> i32 {
    raw_message_id
        .trim_start_matches(|ch: char| !ch.is_ascii_digit())
        .split(|ch: char| !ch.is_ascii_digit())
        .find(|part| !part.is_empty())
        .and_then(|part| part.parse::<i32>().ok())
        .unwrap_or(1)
}

fn metadata_string_list(value: Option<&String>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(value)
        .ok()
        .or_else(|| {
            let single = value.trim();
            if single.is_empty() {
                Some(Vec::new())
            } else {
                Some(vec![single.to_string()])
            }
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::project_session_corpus;
    use crate::{TemboConfig, build_index};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn projects_session_markdown_into_queryable_rows() {
        let temp = tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("sessions/demo/messages")).expect("session dirs");
        fs::write(
            temp.path().join("sessions/demo/index.md"),
            "---\ntitle: Demo Session\nsession_id: demo\nsession_index: 1\nstarted_at: 2026-04-11T10:00:00Z\n---\nSession summary",
        )
        .expect("write session index");
        fs::write(
            temp.path().join("sessions/demo/messages/001.md"),
            "---\nsession_id: demo\nmessage_id: 001\nturn_index: 1\nspeaker: user\nrole: user\nentities: [Alice]\nevents: [board dinner]\ncomponent_type: fact\n---\nAlice attended the board dinner.",
        )
        .expect("write message");

        let index = build_index(temp.path(), &TemboConfig::default()).expect("index");
        let corpus = project_session_corpus(&index);

        assert_eq!(corpus.sessions.len(), 1);
        assert_eq!(corpus.messages.len(), 1);
        assert_eq!(corpus.message_components.len(), 1);
        assert_eq!(corpus.sessions[0].session_id, "demo");
        assert_eq!(corpus.messages[0].speaker, "user");
    }
}
