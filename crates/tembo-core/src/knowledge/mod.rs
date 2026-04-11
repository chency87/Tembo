mod arrow;
mod mirror;
mod sessions;

pub(crate) use arrow::{
    aliases_batch, benchmark_evidence_batch, benchmark_questions_batch, dialogues_batch,
    document_entities_batch, document_events_batch, document_sources_batch, document_tags_batch,
    document_time_spans_batch, documents_batch, entities_batch, events_batch,
    message_components_batch, messages_batch, participants_batch, sessions_batch,
    source_support_batch, time_spans_batch,
};
pub(crate) use mirror::{ensure_unified_knowledge_mirror, register_unified_knowledge_mirror};
pub(crate) use sessions::project_session_corpus;

use crate::domain::{EntityType, VaultIndex};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DocumentRow {
    pub(crate) document_id: String,
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) doc_type: String,
    pub(crate) knowledge_type: String,
    pub(crate) source_layer: String,
    pub(crate) status: String,
    pub(crate) summary: String,
    pub(crate) content_hash: String,
    pub(crate) timestamp_ts: Option<i64>,
    pub(crate) updated_at_ts: Option<i64>,
    pub(crate) confidence: f64,
    pub(crate) session_id: Option<String>,
    pub(crate) message_id: Option<String>,
    pub(crate) metadata_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DocumentEntityRow {
    pub(crate) document_entity_id: String,
    pub(crate) document_id: String,
    pub(crate) entity_id: String,
    pub(crate) entity_name: String,
    pub(crate) canonical_entity_id: Option<String>,
    pub(crate) alias_of_entity_id: Option<String>,
    pub(crate) mention_role: String,
    pub(crate) confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DocumentEventRow {
    pub(crate) document_event_id: String,
    pub(crate) document_id: String,
    pub(crate) event_id: String,
    pub(crate) event_name: String,
    pub(crate) event_role: String,
    pub(crate) confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DocumentTimeSpanRow {
    pub(crate) document_time_span_id: String,
    pub(crate) document_id: String,
    pub(crate) time_span_id: String,
    pub(crate) label: String,
    pub(crate) start_ts: Option<i64>,
    pub(crate) end_ts: Option<i64>,
    pub(crate) granularity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DocumentTagRow {
    pub(crate) document_tag_id: String,
    pub(crate) document_id: String,
    pub(crate) tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DocumentSourceRow {
    pub(crate) document_source_id: String,
    pub(crate) document_id: String,
    pub(crate) source_kind: String,
    pub(crate) source_ref: String,
    pub(crate) source_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DialogueRow {
    pub(crate) dialogue_id: String,
    pub(crate) sample_id: String,
    pub(crate) speaker_a: String,
    pub(crate) speaker_b: String,
    pub(crate) source_path: String,
    pub(crate) session_count: i32,
    pub(crate) message_count: i32,
    pub(crate) metadata_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SessionRow {
    pub(crate) session_id: String,
    pub(crate) dialogue_id: String,
    pub(crate) session_index: i32,
    pub(crate) session_label: String,
    pub(crate) started_at_raw: String,
    pub(crate) started_at_ts: Option<i64>,
    pub(crate) summary_page_id: Option<String>,
    pub(crate) summary_text: Option<String>,
    pub(crate) message_count: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MessageRow {
    pub(crate) message_id: String,
    pub(crate) raw_message_id: String,
    pub(crate) dialogue_id: String,
    pub(crate) session_id: String,
    pub(crate) source_path: String,
    pub(crate) turn_index: i32,
    pub(crate) speaker: String,
    pub(crate) role: String,
    pub(crate) text: String,
    pub(crate) img_urls: Vec<String>,
    pub(crate) blip_caption: Option<String>,
    pub(crate) query_text: Option<String>,
    pub(crate) timestamp_ts: Option<i64>,
    pub(crate) metadata_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MessageComponentRow {
    pub(crate) component_id: String,
    pub(crate) message_id: String,
    pub(crate) session_id: String,
    pub(crate) dialogue_id: String,
    pub(crate) component_type: String,
    pub(crate) subject_entity_id: Option<String>,
    pub(crate) predicate: Option<String>,
    pub(crate) object_entity_id: Option<String>,
    pub(crate) object_text: Option<String>,
    pub(crate) normalized_value: Option<String>,
    pub(crate) time_span_id: Option<String>,
    pub(crate) event_id: Option<String>,
    pub(crate) confidence: f64,
    pub(crate) state: String,
    pub(crate) source_span_start: Option<i32>,
    pub(crate) source_span_end: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EntityRow {
    pub(crate) entity_id: String,
    pub(crate) entity_type: String,
    pub(crate) canonical_name: String,
    pub(crate) home_page_id: Option<String>,
    pub(crate) status: String,
    pub(crate) metadata_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AliasRow {
    pub(crate) alias_id: String,
    pub(crate) entity_id: String,
    pub(crate) alias_text: String,
    pub(crate) alias_kind: String,
    pub(crate) weight: f64,
    pub(crate) is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EventRow {
    pub(crate) event_id: String,
    pub(crate) event_type: String,
    pub(crate) canonical_title: String,
    pub(crate) description: Option<String>,
    pub(crate) location_entity_id: Option<String>,
    pub(crate) time_span_id: Option<String>,
    pub(crate) status: String,
    pub(crate) confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ParticipantRow {
    pub(crate) participant_id: String,
    pub(crate) event_id: String,
    pub(crate) entity_id: String,
    pub(crate) role: String,
    pub(crate) status: String,
    pub(crate) confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TimeSpanRow {
    pub(crate) time_span_id: String,
    pub(crate) label: String,
    pub(crate) start_ts: Option<i64>,
    pub(crate) end_ts: Option<i64>,
    pub(crate) granularity: String,
    pub(crate) anchor_session_id: Option<String>,
    pub(crate) normalized_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SourceSupportRow {
    pub(crate) support_id: String,
    pub(crate) target_kind: String,
    pub(crate) target_id: String,
    pub(crate) source_kind: String,
    pub(crate) source_id: String,
    pub(crate) support_role: String,
    pub(crate) weight: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BenchmarkQuestionRow {
    pub(crate) benchmark_question_id: String,
    pub(crate) dialogue_id: String,
    pub(crate) question: String,
    pub(crate) answer: String,
    pub(crate) category: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BenchmarkEvidenceRow {
    pub(crate) benchmark_evidence_id: String,
    pub(crate) benchmark_question_id: String,
    pub(crate) message_id: String,
    pub(crate) raw_message_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct DialogueCorpus {
    pub(crate) dialogues: Vec<DialogueRow>,
    pub(crate) sessions: Vec<SessionRow>,
    pub(crate) messages: Vec<MessageRow>,
    pub(crate) message_components: Vec<MessageComponentRow>,
    pub(crate) entities: Vec<EntityRow>,
    pub(crate) aliases: Vec<AliasRow>,
    pub(crate) events: Vec<EventRow>,
    pub(crate) participants: Vec<ParticipantRow>,
    pub(crate) time_spans: Vec<TimeSpanRow>,
    pub(crate) source_support: Vec<SourceSupportRow>,
    pub(crate) benchmark_questions: Vec<BenchmarkQuestionRow>,
    pub(crate) benchmark_evidence: Vec<BenchmarkEvidenceRow>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct UnifiedKnowledgeRows {
    pub(crate) documents: Vec<DocumentRow>,
    pub(crate) document_entities: Vec<DocumentEntityRow>,
    pub(crate) document_events: Vec<DocumentEventRow>,
    pub(crate) document_time_spans: Vec<DocumentTimeSpanRow>,
    pub(crate) document_tags: Vec<DocumentTagRow>,
    pub(crate) document_sources: Vec<DocumentSourceRow>,
}

pub(crate) fn project_documents(index: &VaultIndex) -> Vec<DocumentRow> {
    index
        .nodes
        .iter()
        .filter(|node| node.content_raw.is_some())
        .map(|node| {
            let timestamp_ts = parse_timestamp(node.metadata.get("timestamp")).or_else(|| {
                node.date_days_since_epoch
                    .map(days_since_epoch_to_timestamp)
            });
            let updated_at_ts = parse_timestamp(node.metadata.get("updated_at"));
            let session_id = if node.path.starts_with("sessions/") {
                node.metadata
                    .get("session_id")
                    .cloned()
                    .or_else(|| session_id_from_path(&node.path))
            } else {
                None
            };
            let message_id = node.metadata.get("message_id").cloned().or_else(|| {
                if node.path.starts_with("sessions/") && node.path.contains("/messages/") {
                    path_stem(&node.path)
                } else {
                    None
                }
            });

            DocumentRow {
                document_id: node.path.clone(),
                path: node.path.clone(),
                title: node.title.clone(),
                doc_type: infer_doc_type(node),
                knowledge_type: infer_knowledge_type(node),
                source_layer: infer_source_layer(&node.path),
                status: node
                    .metadata
                    .get("status")
                    .cloned()
                    .unwrap_or_else(|| "validated".to_string()),
                summary: node
                    .metadata
                    .get("summary")
                    .cloned()
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or_else(|| {
                        summarize_content(node.content_raw.as_deref().unwrap_or_default())
                    }),
                content_hash: node.content_hash.clone(),
                timestamp_ts,
                updated_at_ts,
                confidence: node
                    .metadata
                    .get("confidence")
                    .and_then(|value| value.parse::<f64>().ok())
                    .unwrap_or(1.0),
                session_id,
                message_id,
                metadata_json: serde_json::to_string(&node.metadata)
                    .unwrap_or_else(|_| "{}".to_string()),
            }
        })
        .collect()
}

pub(crate) fn project_unified_knowledge(index: &VaultIndex) -> UnifiedKnowledgeRows {
    let documents = project_documents(index);
    let mut rows = UnifiedKnowledgeRows {
        documents,
        ..UnifiedKnowledgeRows::default()
    };

    for document in &rows.documents {
        let Some(node) = index.nodes.iter().find(|node| node.path == document.path) else {
            continue;
        };

        for (idx, entity_name) in metadata_string_list(node.metadata.get("entities"))
            .into_iter()
            .enumerate()
        {
            let entity_id = normalize_identifier(&entity_name);
            rows.document_entities.push(DocumentEntityRow {
                document_entity_id: format!("{}::entity::{idx}", document.document_id),
                document_id: document.document_id.clone(),
                entity_id: entity_id.clone(),
                entity_name,
                canonical_entity_id: Some(entity_id),
                alias_of_entity_id: None,
                mention_role: if idx == 0 {
                    "primary".to_string()
                } else {
                    "secondary".to_string()
                },
                confidence: document.confidence,
            });
        }

        for (idx, event_name) in metadata_event_list(&node.metadata).into_iter().enumerate() {
            rows.document_events.push(DocumentEventRow {
                document_event_id: format!("{}::event::{idx}", document.document_id),
                document_id: document.document_id.clone(),
                event_id: normalize_identifier(&event_name),
                event_name,
                event_role: if idx == 0 {
                    "primary".to_string()
                } else {
                    "mentioned".to_string()
                },
                confidence: document.confidence,
            });
        }

        if let Some(timestamp_ts) = document.timestamp_ts {
            let label = node
                .metadata
                .get("timestamp")
                .cloned()
                .or_else(|| node.metadata.get("date").cloned())
                .unwrap_or_else(|| timestamp_ts.to_string());
            rows.document_time_spans.push(DocumentTimeSpanRow {
                document_time_span_id: format!("{}::time", document.document_id),
                document_id: document.document_id.clone(),
                time_span_id: format!("{}::time", document.document_id),
                label: label.clone(),
                start_ts: Some(timestamp_ts),
                end_ts: Some(timestamp_ts),
                granularity: infer_time_granularity(&label),
            });
        }

        for (idx, tag) in node.tags.iter().enumerate() {
            rows.document_tags.push(DocumentTagRow {
                document_tag_id: format!("{}::tag::{idx}", document.document_id),
                document_id: document.document_id.clone(),
                tag: tag.clone(),
            });
        }

        for (idx, source_ref) in metadata_string_list(node.metadata.get("source_refs"))
            .into_iter()
            .enumerate()
        {
            rows.document_sources.push(DocumentSourceRow {
                document_source_id: format!("{}::source::{idx}", document.document_id),
                document_id: document.document_id.clone(),
                source_kind: "frontmatter".to_string(),
                source_ref,
                source_path: Some(document.path.clone()),
            });
        }
    }

    rows
}

fn infer_doc_type(node: &crate::domain::NodeRow) -> String {
    node.metadata
        .get("doc_type")
        .cloned()
        .unwrap_or_else(|| infer_page_kind(&node.path))
}

fn infer_knowledge_type(node: &crate::domain::NodeRow) -> String {
    node.metadata
        .get("knowledge_type")
        .cloned()
        .unwrap_or_else(|| match infer_source_layer(&node.path).as_str() {
            "session" => "memory".to_string(),
            "raw" => "wiki".to_string(),
            "wiki" => "wiki".to_string(),
            _ => "derived".to_string(),
        })
}

fn infer_page_kind(path: &str) -> String {
    if path == "index.md" {
        "index".to_string()
    } else if path.starts_with("sessions/") && path.ends_with("/index.md") {
        "session".to_string()
    } else if path.starts_with("sessions/") && path.contains("/messages/") {
        "session_message".to_string()
    } else if path.ends_with("log.md") {
        "log".to_string()
    } else if path.starts_with("raw/") {
        "raw_note".to_string()
    } else if path.starts_with("wiki/entities/") {
        "wiki_entity".to_string()
    } else if path.starts_with("wiki/concepts/") {
        "wiki_concept".to_string()
    } else if path.starts_with("wiki/analyses/") {
        "analysis".to_string()
    } else {
        "note".to_string()
    }
}

fn infer_source_layer(path: &str) -> String {
    if path.starts_with("raw/") {
        "raw".to_string()
    } else if path.starts_with("sessions/") {
        "session".to_string()
    } else if path.starts_with("wiki/") {
        "wiki".to_string()
    } else {
        "derived".to_string()
    }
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

fn metadata_event_list(metadata: &std::collections::BTreeMap<String, String>) -> Vec<String> {
    if metadata.contains_key("events") {
        metadata_string_list(metadata.get("events"))
    } else {
        metadata_string_list(metadata.get("event"))
    }
}

fn parse_timestamp(raw: Option<&String>) -> Option<i64> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(value) = DateTime::parse_from_rfc3339(raw) {
        return Some(value.timestamp_millis());
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        && let Some(dt) = date.and_hms_opt(0, 0, 0)
    {
        return Some(Utc.from_utc_datetime(&dt).timestamp_millis());
    }
    None
}

fn infer_time_granularity(label: &str) -> String {
    if label.len() == 10 && label.chars().nth(4) == Some('-') {
        "day".to_string()
    } else {
        "instant".to_string()
    }
}

fn days_since_epoch_to_timestamp(days_since_epoch: i32) -> i64 {
    i64::from(days_since_epoch) * 86_400_000
}

fn session_id_from_path(path: &str) -> Option<String> {
    let mut parts = path.split('/');
    match (parts.next(), parts.next()) {
        (Some("sessions"), Some(session_id)) => Some(session_id.to_string()),
        _ => None,
    }
}

fn path_stem(path: &str) -> Option<String> {
    path.rsplit('/')
        .next()
        .map(|part| part.trim_end_matches(".md").to_string())
}

fn normalize_identifier(value: &str) -> String {
    let normalized = value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect::<String>();
    normalized
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn summarize_content(content: &str) -> String {
    content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .unwrap_or_default()
        .chars()
        .take(240)
        .collect()
}

fn _entity_type_string(entity_type: EntityType) -> &'static str {
    entity_type.as_str()
}
