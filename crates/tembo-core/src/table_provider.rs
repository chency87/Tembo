use async_trait::async_trait;
use datafusion::catalog::{Session, TableProvider};
use datafusion::datasource::{MemTable, provider_as_source};
use datafusion::logical_expr::{LogicalPlanBuilder, TableProviderFilterPushDown, TableType};
use datafusion::physical_plan::ExecutionPlan;
use datafusion::prelude::Expr;
use datafusion::{arrow::datatypes::SchemaRef, arrow::record_batch::RecordBatch};
use std::any::Any;
use std::fmt;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct TemboTableProvider {
    mem_table: Arc<MemTable>,
}

impl TemboTableProvider {
    pub(crate) fn new(
        schema: SchemaRef,
        partitions: Vec<Vec<RecordBatch>>,
    ) -> datafusion::error::Result<Self> {
        Ok(Self {
            mem_table: Arc::new(MemTable::try_new(schema, partitions)?),
        })
    }
}

impl fmt::Debug for TemboTableProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TemboTableProvider")
            .field("schema", &self.mem_table.schema())
            .field("partitions", &self.mem_table.batches.len())
            .finish()
    }
}

#[async_trait]
impl TableProvider for TemboTableProvider {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn schema(&self) -> SchemaRef {
        self.mem_table.schema()
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    fn supports_filters_pushdown(
        &self,
        filters: &[&Expr],
    ) -> datafusion::error::Result<Vec<TableProviderFilterPushDown>> {
        Ok(vec![TableProviderFilterPushDown::Exact; filters.len()])
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&Vec<usize>>,
        filters: &[Expr],
        limit: Option<usize>,
    ) -> datafusion::error::Result<Arc<dyn ExecutionPlan>> {
        let mem_table: Arc<dyn TableProvider> = self.mem_table.clone();
        let builder = if filters.is_empty() {
            LogicalPlanBuilder::scan_with_filters_fetch(
                "tembo",
                provider_as_source(mem_table),
                projection.cloned(),
                vec![],
                limit,
            )?
        } else {
            let mut builder =
                LogicalPlanBuilder::scan("tembo", provider_as_source(mem_table), None)?;

            if let Some(filter) = filters.iter().cloned().reduce(|acc, expr| acc.and(expr)) {
                builder = builder.filter(filter)?;
            }

            if let Some(indices) = projection {
                builder = builder.select(indices.iter().copied())?;
            }

            if let Some(row_limit) = limit {
                builder = builder.limit(0, Some(row_limit))?;
            }

            builder
        };

        let plan = builder.build()?;
        state.create_physical_plan(&plan).await
    }
}

#[cfg(test)]
mod tests {
    use super::TemboTableProvider;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::catalog::TableProvider;
    use datafusion::logical_expr::{TableProviderFilterPushDown, col, lit};
    use std::sync::Arc;

    #[test]
    fn supports_exact_pushdown_for_forwarded_filters() {
        let provider = TemboTableProvider::new(
            Arc::new(Schema::new(vec![Field::new(
                "entity_type",
                DataType::Utf8,
                false,
            )])),
            vec![vec![]],
        )
        .expect("provider");
        let filters = [col("entity_type").eq(lit("Model"))];
        let filter_refs = filters.iter().collect::<Vec<_>>();

        let support = provider
            .supports_filters_pushdown(&filter_refs)
            .expect("pushdown support");

        assert_eq!(support, vec![TableProviderFilterPushDown::Exact]);
    }

    #[test]
    fn rejects_missing_partitions() {
        let err = TemboTableProvider::new(
            Arc::new(Schema::new(vec![Field::new("path", DataType::Utf8, false)])),
            vec![],
        )
        .expect_err("missing partitions should fail");

        assert!(err.to_string().contains("No partitions provided"));
    }
}
