use crate::domain::{AssetRow, EdgeRow, NodeRow};
use crate::error::Result;
use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Date32Array, Int32Array, Int64Array, ListArray, ListBuilder,
    StringArray, StringBuilder,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) fn nodes_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("path", DataType::Utf8, false),
        Field::new("title", DataType::Utf8, false),
        Field::new("mime_type", DataType::Utf8, false),
        Field::new("entity_type", DataType::Utf8, false),
        Field::new("content_hash", DataType::Utf8, false),
        Field::new(
            "tags",
            DataType::List(Arc::new(Field::new("item", DataType::Utf8, true))),
            false,
        ),
        Field::new(
            "aliases",
            DataType::List(Arc::new(Field::new("item", DataType::Utf8, true))),
            false,
        ),
        Field::new("date", DataType::Date32, true),
        Field::new("metadata", DataType::Utf8, false),
        Field::new(
            "references",
            DataType::List(Arc::new(Field::new("item", DataType::Utf8, true))),
            false,
        ),
        Field::new("content_raw", DataType::Utf8, true),
    ]))
}

pub(crate) fn edges_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("source_path", DataType::Utf8, false),
        Field::new("target_path", DataType::Utf8, true),
        Field::new("raw_target", DataType::Utf8, false),
        Field::new("context", DataType::Utf8, true),
        Field::new("link_type", DataType::Utf8, false),
        Field::new("is_broken", DataType::Boolean, false),
        Field::new("ambiguous", DataType::Boolean, false),
    ]))
}

pub(crate) fn assets_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("path", DataType::Utf8, false),
        Field::new("mime_type", DataType::Utf8, false),
        Field::new("file_size_bytes", DataType::Int64, false),
        Field::new("img_width", DataType::Int32, true),
        Field::new("img_height", DataType::Int32, true),
        Field::new("pdf_page_count", DataType::Int32, true),
        Field::new("pdf_title", DataType::Utf8, true),
        Field::new("exif_created", DataType::Int64, true),
    ]))
}

pub(crate) fn nodes_batch(rows: &[NodeRow]) -> Result<RecordBatch> {
    let schema = nodes_schema();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.path.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.title.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.mime_type.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.entity_type.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.content_hash.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(string_list_array(
            rows.iter().map(|row| row.tags.clone()).collect(),
        )),
        Arc::new(string_list_array(
            rows.iter().map(|row| row.aliases.clone()).collect(),
        )),
        Arc::new(Date32Array::from(
            rows.iter()
                .map(|row| row.date_days_since_epoch)
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(metadata_json(&row.metadata)))
                .collect::<Vec<_>>(),
        )),
        Arc::new(string_list_array(
            rows.iter()
                .map(|row| {
                    row.references
                        .iter()
                        .map(|(t, _)| t.clone())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<Vec<String>>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.content_raw.as_deref())
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn edges_batch(rows: &[EdgeRow]) -> Result<RecordBatch> {
    let schema = edges_schema();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.source_path.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.target_path.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.raw_target.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.context.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.link_type.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(BooleanArray::from(
            rows.iter().map(|row| row.is_broken).collect::<Vec<_>>(),
        )),
        Arc::new(BooleanArray::from(
            rows.iter().map(|row| row.ambiguous).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

pub(crate) fn assets_batch(rows: &[AssetRow]) -> Result<RecordBatch> {
    let schema = assets_schema();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.path.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.mime_type.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|row| row.file_size_bytes)
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.img_width).collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter().map(|row| row.img_height).collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter()
                .map(|row| row.pdf_page_count)
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.pdf_title.as_deref())
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter().map(|row| row.exif_created).collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn string_list_array(values: Vec<Vec<String>>) -> ListArray {
    let mut builder = ListBuilder::new(StringBuilder::new());

    for items in values {
        for item in items {
            builder.values().append_value(item);
        }
        builder.append(true);
    }

    builder.finish()
}

fn metadata_json(metadata: &BTreeMap<String, String>) -> String {
    serde_json::to_string(metadata).unwrap_or_else(|_| "{}".to_string())
}
