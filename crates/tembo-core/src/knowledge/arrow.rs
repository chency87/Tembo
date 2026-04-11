use crate::error::Result;
use crate::knowledge::{
    AliasRow, BenchmarkEvidenceRow, BenchmarkQuestionRow, DialogueRow, DocumentEntityRow,
    DocumentEventRow, DocumentRow, DocumentSourceRow, DocumentTagRow, DocumentTimeSpanRow,
    EntityRow, EventRow, MessageComponentRow, MessageRow, ParticipantRow, SessionRow,
    SourceSupportRow, TimeSpanRow,
};
use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Float64Array, Int32Array, ListArray, ListBuilder, StringArray,
    StringBuilder, TimestampMillisecondArray,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef, TimeUnit};
use datafusion::arrow::record_batch::RecordBatch;
use std::sync::Arc;

pub(crate) fn dialogues_batch(rows: &[DialogueRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("dialogue_id", DataType::Utf8, false),
        Field::new("sample_id", DataType::Utf8, false),
        Field::new("speaker_a", DataType::Utf8, false),
        Field::new("speaker_b", DataType::Utf8, false),
        Field::new("source_path", DataType::Utf8, false),
        Field::new("session_count", DataType::Int32, false),
        Field::new("message_count", DataType::Int32, false),
        Field::new("metadata_json", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.dialogue_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.sample_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.speaker_a.as_str()).collect()),
        string_col(rows.iter().map(|row| row.speaker_b.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_path.as_str()).collect()),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.session_count).collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.message_count).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.metadata_json.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn documents_batch(rows: &[DocumentRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("document_id", DataType::Utf8, false),
        Field::new("path", DataType::Utf8, false),
        Field::new("title", DataType::Utf8, false),
        Field::new("doc_type", DataType::Utf8, false),
        Field::new("knowledge_type", DataType::Utf8, false),
        Field::new("source_layer", DataType::Utf8, false),
        Field::new("status", DataType::Utf8, false),
        Field::new("summary", DataType::Utf8, false),
        Field::new("content_hash", DataType::Utf8, false),
        Field::new(
            "timestamp_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new(
            "updated_at_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new("confidence", DataType::Float64, false),
        Field::new("session_id", DataType::Utf8, true),
        Field::new("message_id", DataType::Utf8, true),
        Field::new("metadata_json", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.document_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.path.as_str()).collect()),
        string_col(rows.iter().map(|row| row.title.as_str()).collect()),
        string_col(rows.iter().map(|row| row.doc_type.as_str()).collect()),
        string_col(rows.iter().map(|row| row.knowledge_type.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_layer.as_str()).collect()),
        string_col(rows.iter().map(|row| row.status.as_str()).collect()),
        string_col(rows.iter().map(|row| row.summary.as_str()).collect()),
        string_col(rows.iter().map(|row| row.content_hash.as_str()).collect()),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.timestamp_ts).collect::<Vec<_>>(),
        )),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.updated_at_ts).collect::<Vec<_>>(),
        )),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.confidence).collect::<Vec<_>>(),
        )),
        opt_string_col(rows.iter().map(|row| row.session_id.as_deref()).collect()),
        opt_string_col(rows.iter().map(|row| row.message_id.as_deref()).collect()),
        string_col(rows.iter().map(|row| row.metadata_json.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn document_entities_batch(rows: &[DocumentEntityRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("document_entity_id", DataType::Utf8, false),
        ("document_id", DataType::Utf8, false),
        ("entity_id", DataType::Utf8, false),
        ("entity_name", DataType::Utf8, false),
        ("canonical_entity_id", DataType::Utf8, true),
        ("alias_of_entity_id", DataType::Utf8, true),
        ("mention_role", DataType::Utf8, false),
        ("confidence", DataType::Float64, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.document_entity_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.document_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.entity_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.entity_name.as_str()).collect()),
        opt_string_col(
            rows.iter()
                .map(|row| row.canonical_entity_id.as_deref())
                .collect(),
        ),
        opt_string_col(
            rows.iter()
                .map(|row| row.alias_of_entity_id.as_deref())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.mention_role.as_str()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.confidence).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn document_events_batch(rows: &[DocumentEventRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("document_event_id", DataType::Utf8, false),
        ("document_id", DataType::Utf8, false),
        ("event_id", DataType::Utf8, false),
        ("event_name", DataType::Utf8, false),
        ("event_role", DataType::Utf8, false),
        ("confidence", DataType::Float64, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.document_event_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.document_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.event_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.event_name.as_str()).collect()),
        string_col(rows.iter().map(|row| row.event_role.as_str()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.confidence).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn document_time_spans_batch(rows: &[DocumentTimeSpanRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("document_time_span_id", DataType::Utf8, false),
        Field::new("document_id", DataType::Utf8, false),
        Field::new("time_span_id", DataType::Utf8, false),
        Field::new("label", DataType::Utf8, false),
        Field::new(
            "start_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new(
            "end_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new("granularity", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.document_time_span_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.document_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.time_span_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.label.as_str()).collect()),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.start_ts).collect::<Vec<_>>(),
        )),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.end_ts).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.granularity.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn document_tags_batch(rows: &[DocumentTagRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("document_tag_id", DataType::Utf8, false),
        ("document_id", DataType::Utf8, false),
        ("tag", DataType::Utf8, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.document_tag_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.document_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.tag.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn document_sources_batch(rows: &[DocumentSourceRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("document_source_id", DataType::Utf8, false),
        ("document_id", DataType::Utf8, false),
        ("source_kind", DataType::Utf8, false),
        ("source_ref", DataType::Utf8, false),
        ("source_path", DataType::Utf8, true),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.document_source_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.document_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_kind.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_ref.as_str()).collect()),
        opt_string_col(rows.iter().map(|row| row.source_path.as_deref()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn sessions_batch(rows: &[SessionRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("session_id", DataType::Utf8, false),
        Field::new("dialogue_id", DataType::Utf8, false),
        Field::new("session_index", DataType::Int32, false),
        Field::new("session_label", DataType::Utf8, false),
        Field::new("started_at_raw", DataType::Utf8, false),
        Field::new(
            "started_at_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new("summary_page_id", DataType::Utf8, true),
        Field::new("summary_text", DataType::Utf8, true),
        Field::new("message_count", DataType::Int32, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.session_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.dialogue_id.as_str()).collect()),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.session_index).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.session_label.as_str()).collect()),
        string_col(rows.iter().map(|row| row.started_at_raw.as_str()).collect()),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.started_at_ts).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.summary_page_id.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.summary_text.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.message_count).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn messages_batch(rows: &[MessageRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("message_id", DataType::Utf8, false),
        Field::new("raw_message_id", DataType::Utf8, false),
        Field::new("dialogue_id", DataType::Utf8, false),
        Field::new("session_id", DataType::Utf8, false),
        Field::new("source_path", DataType::Utf8, false),
        Field::new("turn_index", DataType::Int32, false),
        Field::new("speaker", DataType::Utf8, false),
        Field::new("role", DataType::Utf8, false),
        Field::new("text", DataType::Utf8, false),
        Field::new(
            "img_urls",
            DataType::List(Arc::new(Field::new("item", DataType::Utf8, true))),
            false,
        ),
        Field::new("blip_caption", DataType::Utf8, true),
        Field::new("query_text", DataType::Utf8, true),
        Field::new(
            "timestamp_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new("metadata_json", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.message_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.raw_message_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.dialogue_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.session_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_path.as_str()).collect()),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.turn_index).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.speaker.as_str()).collect()),
        string_col(rows.iter().map(|row| row.role.as_str()).collect()),
        string_col(rows.iter().map(|row| row.text.as_str()).collect()),
        Arc::new(string_list_array(
            rows.iter().map(|row| row.img_urls.as_slice()).collect(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.blip_caption.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.query_text.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.timestamp_ts).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.metadata_json.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn message_components_batch(rows: &[MessageComponentRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("component_id", DataType::Utf8, false),
        Field::new("message_id", DataType::Utf8, false),
        Field::new("session_id", DataType::Utf8, false),
        Field::new("dialogue_id", DataType::Utf8, false),
        Field::new("component_type", DataType::Utf8, false),
        Field::new("subject_entity_id", DataType::Utf8, true),
        Field::new("predicate", DataType::Utf8, true),
        Field::new("object_entity_id", DataType::Utf8, true),
        Field::new("object_text", DataType::Utf8, true),
        Field::new("normalized_value", DataType::Utf8, true),
        Field::new("time_span_id", DataType::Utf8, true),
        Field::new("event_id", DataType::Utf8, true),
        Field::new("confidence", DataType::Float64, false),
        Field::new("state", DataType::Utf8, false),
        Field::new("source_span_start", DataType::Int32, true),
        Field::new("source_span_end", DataType::Int32, true),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.component_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.message_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.session_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.dialogue_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.component_type.as_str()).collect()),
        opt_string_col(
            rows.iter()
                .map(|row| row.subject_entity_id.as_deref())
                .collect(),
        ),
        opt_string_col(rows.iter().map(|row| row.predicate.as_deref()).collect()),
        opt_string_col(
            rows.iter()
                .map(|row| row.object_entity_id.as_deref())
                .collect(),
        ),
        opt_string_col(rows.iter().map(|row| row.object_text.as_deref()).collect()),
        opt_string_col(
            rows.iter()
                .map(|row| row.normalized_value.as_deref())
                .collect(),
        ),
        opt_string_col(rows.iter().map(|row| row.time_span_id.as_deref()).collect()),
        opt_string_col(rows.iter().map(|row| row.event_id.as_deref()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.confidence).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.state.as_str()).collect()),
        Arc::new(Int32Array::from(
            rows.iter()
                .map(|row| row.source_span_start)
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter()
                .map(|row| row.source_span_end)
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn entities_batch(rows: &[EntityRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("entity_id", DataType::Utf8, false),
        ("entity_type", DataType::Utf8, false),
        ("canonical_name", DataType::Utf8, false),
        ("home_page_id", DataType::Utf8, true),
        ("status", DataType::Utf8, false),
        ("metadata_json", DataType::Utf8, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.entity_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.entity_type.as_str()).collect()),
        string_col(rows.iter().map(|row| row.canonical_name.as_str()).collect()),
        opt_string_col(rows.iter().map(|row| row.home_page_id.as_deref()).collect()),
        string_col(rows.iter().map(|row| row.status.as_str()).collect()),
        string_col(rows.iter().map(|row| row.metadata_json.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn aliases_batch(rows: &[AliasRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("alias_id", DataType::Utf8, false),
        ("entity_id", DataType::Utf8, false),
        ("alias_text", DataType::Utf8, false),
        ("alias_kind", DataType::Utf8, false),
        ("weight", DataType::Float64, false),
        ("is_primary", DataType::Boolean, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.alias_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.entity_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.alias_text.as_str()).collect()),
        string_col(rows.iter().map(|row| row.alias_kind.as_str()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.weight).collect::<Vec<_>>(),
        )),
        Arc::new(BooleanArray::from(
            rows.iter().map(|row| row.is_primary).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn events_batch(rows: &[EventRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("event_id", DataType::Utf8, false),
        ("event_type", DataType::Utf8, false),
        ("canonical_title", DataType::Utf8, false),
        ("description", DataType::Utf8, true),
        ("location_entity_id", DataType::Utf8, true),
        ("time_span_id", DataType::Utf8, true),
        ("status", DataType::Utf8, false),
        ("confidence", DataType::Float64, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.event_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.event_type.as_str()).collect()),
        string_col(
            rows.iter()
                .map(|row| row.canonical_title.as_str())
                .collect(),
        ),
        opt_string_col(rows.iter().map(|row| row.description.as_deref()).collect()),
        opt_string_col(
            rows.iter()
                .map(|row| row.location_entity_id.as_deref())
                .collect(),
        ),
        opt_string_col(rows.iter().map(|row| row.time_span_id.as_deref()).collect()),
        string_col(rows.iter().map(|row| row.status.as_str()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.confidence).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn participants_batch(rows: &[ParticipantRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("participant_id", DataType::Utf8, false),
        ("event_id", DataType::Utf8, false),
        ("entity_id", DataType::Utf8, false),
        ("role", DataType::Utf8, false),
        ("status", DataType::Utf8, false),
        ("confidence", DataType::Float64, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.participant_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.event_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.entity_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.role.as_str()).collect()),
        string_col(rows.iter().map(|row| row.status.as_str()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.confidence).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn time_spans_batch(rows: &[TimeSpanRow]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("time_span_id", DataType::Utf8, false),
        Field::new("label", DataType::Utf8, false),
        Field::new(
            "start_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new(
            "end_ts",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
        Field::new("granularity", DataType::Utf8, false),
        Field::new("anchor_session_id", DataType::Utf8, true),
        Field::new("normalized_json", DataType::Utf8, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.time_span_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.label.as_str()).collect()),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.start_ts).collect::<Vec<_>>(),
        )),
        Arc::new(TimestampMillisecondArray::from(
            rows.iter().map(|row| row.end_ts).collect::<Vec<_>>(),
        )),
        string_col(rows.iter().map(|row| row.granularity.as_str()).collect()),
        opt_string_col(
            rows.iter()
                .map(|row| row.anchor_session_id.as_deref())
                .collect(),
        ),
        string_col(
            rows.iter()
                .map(|row| row.normalized_json.as_str())
                .collect(),
        ),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn source_support_batch(rows: &[SourceSupportRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("support_id", DataType::Utf8, false),
        ("target_kind", DataType::Utf8, false),
        ("target_id", DataType::Utf8, false),
        ("source_kind", DataType::Utf8, false),
        ("source_id", DataType::Utf8, false),
        ("support_role", DataType::Utf8, false),
        ("weight", DataType::Float64, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(rows.iter().map(|row| row.support_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.target_kind.as_str()).collect()),
        string_col(rows.iter().map(|row| row.target_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_kind.as_str()).collect()),
        string_col(rows.iter().map(|row| row.source_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.support_role.as_str()).collect()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.weight).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn benchmark_questions_batch(rows: &[BenchmarkQuestionRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("benchmark_question_id", DataType::Utf8, false),
        ("dialogue_id", DataType::Utf8, false),
        ("question", DataType::Utf8, false),
        ("answer", DataType::Utf8, false),
        ("category", DataType::Int32, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.benchmark_question_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.dialogue_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.question.as_str()).collect()),
        string_col(rows.iter().map(|row| row.answer.as_str()).collect()),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.category).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn benchmark_evidence_batch(rows: &[BenchmarkEvidenceRow]) -> Result<RecordBatch> {
    let schema = simple_schema(&[
        ("benchmark_evidence_id", DataType::Utf8, false),
        ("benchmark_question_id", DataType::Utf8, false),
        ("message_id", DataType::Utf8, false),
        ("raw_message_id", DataType::Utf8, false),
    ]);
    let arrays: Vec<ArrayRef> = vec![
        string_col(
            rows.iter()
                .map(|row| row.benchmark_evidence_id.as_str())
                .collect(),
        ),
        string_col(
            rows.iter()
                .map(|row| row.benchmark_question_id.as_str())
                .collect(),
        ),
        string_col(rows.iter().map(|row| row.message_id.as_str()).collect()),
        string_col(rows.iter().map(|row| row.raw_message_id.as_str()).collect()),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn simple_schema(fields: &[(&str, DataType, bool)]) -> SchemaRef {
    Arc::new(Schema::new(
        fields
            .iter()
            .map(|(name, data_type, nullable)| Field::new(*name, data_type.clone(), *nullable))
            .collect::<Vec<_>>(),
    ))
}

fn string_col(values: Vec<&str>) -> ArrayRef {
    Arc::new(StringArray::from(
        values.into_iter().map(Some).collect::<Vec<_>>(),
    ))
}

fn opt_string_col(values: Vec<Option<&str>>) -> ArrayRef {
    Arc::new(StringArray::from(values))
}

fn string_list_array(values: Vec<&[String]>) -> ListArray {
    let mut builder = ListBuilder::new(StringBuilder::new());
    for items in values {
        for item in items {
            builder.values().append_value(item);
        }
        builder.append(true);
    }
    builder.finish()
}
