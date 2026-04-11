use crate::diagnostics::BuildDiagnostic;
use crate::error::{Result, TemboError};
use datafusion::arrow::array::{Array, StringArray};
use datafusion::prelude::SessionContext;

pub(crate) async fn run_integrity_checks(context: &SessionContext) -> Result<Vec<BuildDiagnostic>> {
    let mut diagnostics = Vec::new();

    for path in collect_string_column(
        context,
        "SELECT a.path \
         FROM assets a \
         LEFT JOIN edges e ON a.path = e.target_path \
         WHERE e.target_path IS NULL \
         ORDER BY a.path",
    )
    .await?
    {
        diagnostics.push(BuildDiagnostic::orphaned_asset(path));
    }

    for path in collect_string_column(
        context,
        "SELECT path \
         FROM nodes \
         WHERE entity_type = 'Model' \
           AND metadata NOT LIKE '%\"version\":%' \
         ORDER BY path",
    )
    .await?
    {
        diagnostics.push(BuildDiagnostic::broken_entity(
            path,
            "Model nodes must include a version metadata value".to_string(),
        ));
    }

    Ok(diagnostics)
}

async fn collect_string_column(context: &SessionContext, sql: &str) -> Result<Vec<String>> {
    let batches = context.sql(sql).await?.collect().await?;
    let mut values = Vec::new();

    for batch in batches {
        let Some(column) = batch.columns().first() else {
            continue;
        };
        let Some(strings) = column.as_any().downcast_ref::<StringArray>() else {
            return Err(TemboError::DataFusion(
                datafusion::error::DataFusionError::Execution(format!(
                    "expected Utf8 string column from integrity query: {sql}"
                )),
            ));
        };
        for row in 0..strings.len() {
            if strings.is_valid(row) {
                values.push(strings.value(row).to_string());
            }
        }
    }

    Ok(values)
}
