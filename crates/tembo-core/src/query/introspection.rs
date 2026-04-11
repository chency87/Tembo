use crate::error::Result;
use crate::table_provider::TemboTableProvider;
use datafusion::arrow::array::{ArrayRef, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::prelude::SessionContext;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct TableMeta<'a> {
    pub(crate) table_name: &'a str,
    pub(crate) object_type: &'a str,
    pub(crate) source: &'a str,
    pub(crate) description: &'a str,
}

#[derive(Debug, Clone)]
pub(crate) struct ViewMeta<'a> {
    pub(crate) view_name: &'a str,
    pub(crate) sql: &'a str,
    pub(crate) description: &'a str,
}

#[derive(Debug, Clone)]
struct ColumnMeta {
    object_name: String,
    column_name: String,
    data_type: String,
    nullable: bool,
    ordinal_position: i64,
    object_type: String,
}

pub(crate) async fn register_introspection_tables(
    context: &SessionContext,
    tables: &[TableMeta<'_>],
    views: &[ViewMeta<'_>],
) -> Result<()> {
    let tables_batch = tables_batch(tables)?;
    let columns = collect_columns(context, tables, views).await?;
    let columns_batch = columns_batch(&columns)?;
    let views_batch = views_batch(views)?;

    context.register_table(
        "tembo_tables",
        Arc::new(TemboTableProvider::new(
            tables_batch.schema(),
            vec![vec![tables_batch]],
        )?),
    )?;
    context.register_table(
        "tembo_columns",
        Arc::new(TemboTableProvider::new(
            columns_batch.schema(),
            vec![vec![columns_batch]],
        )?),
    )?;
    context.register_table(
        "tembo_views",
        Arc::new(TemboTableProvider::new(
            views_batch.schema(),
            vec![vec![views_batch]],
        )?),
    )?;
    Ok(())
}

async fn collect_columns(
    context: &SessionContext,
    tables: &[TableMeta<'_>],
    views: &[ViewMeta<'_>],
) -> Result<Vec<ColumnMeta>> {
    let mut rows = Vec::new();
    for table in tables {
        let fields = match table.table_name {
            "tembo_tables" => tembo_tables_schema().fields().to_vec(),
            "tembo_columns" => tembo_columns_schema().fields().to_vec(),
            "tembo_views" => tembo_views_schema().fields().to_vec(),
            _ => context
                .table(table.table_name)
                .await?
                .schema()
                .fields()
                .to_vec(),
        };
        for (index, field) in fields.iter().enumerate() {
            rows.push(ColumnMeta {
                object_name: table.table_name.to_string(),
                column_name: field.name().clone(),
                data_type: format!("{}", field.data_type()),
                nullable: field.is_nullable(),
                ordinal_position: index as i64 + 1,
                object_type: table.object_type.to_string(),
            });
        }
    }
    for view in views {
        let dataframe = context.table(view.view_name).await?;
        for (index, field) in dataframe.schema().fields().iter().enumerate() {
            rows.push(ColumnMeta {
                object_name: view.view_name.to_string(),
                column_name: field.name().clone(),
                data_type: format!("{}", field.data_type()),
                nullable: field.is_nullable(),
                ordinal_position: index as i64 + 1,
                object_type: "view".to_string(),
            });
        }
    }
    Ok(rows)
}

fn tables_batch(rows: &[TableMeta<'_>]) -> Result<RecordBatch> {
    let schema = tembo_tables_schema();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.table_name))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.object_type))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter().map(|row| Some(row.source)).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.description))
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn columns_batch(rows: &[ColumnMeta]) -> Result<RecordBatch> {
    let schema = tembo_columns_schema();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.object_name.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.column_name.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.data_type.as_str()))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(if row.nullable { "YES" } else { "NO" }))
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|row| row.ordinal_position)
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.object_type.as_str()))
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn views_batch(rows: &[ViewMeta<'_>]) -> Result<RecordBatch> {
    let schema = tembo_views_schema();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.view_name))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter().map(|row| Some(row.sql)).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| Some(row.description))
                .collect::<Vec<_>>(),
        )),
    ];
    Ok(RecordBatch::try_new(schema, arrays)?)
}

fn tembo_tables_schema() -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("table_name", DataType::Utf8, false),
        Field::new("object_type", DataType::Utf8, false),
        Field::new("source", DataType::Utf8, false),
        Field::new("description", DataType::Utf8, false),
    ]))
}

fn tembo_columns_schema() -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("object_name", DataType::Utf8, false),
        Field::new("column_name", DataType::Utf8, false),
        Field::new("data_type", DataType::Utf8, false),
        Field::new("nullable", DataType::Utf8, false),
        Field::new("ordinal_position", DataType::Int64, false),
        Field::new("object_type", DataType::Utf8, false),
    ]))
}

fn tembo_views_schema() -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("view_name", DataType::Utf8, false),
        Field::new("sql", DataType::Utf8, false),
        Field::new("description", DataType::Utf8, false),
    ]))
}
