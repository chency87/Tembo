use crate::error::{Result, TemboError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalDatasetFormat {
    Csv,
    Json,
    Parquet,
}

impl ExternalDatasetFormat {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "csv" => Ok(Self::Csv),
            "json" => Ok(Self::Json),
            "parquet" => Ok(Self::Parquet),
            _ => Err(TemboError::UnsupportedExternalDatasetFormat(
                raw.to_string(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ExternalDatasetFormat;

    #[test]
    fn rejects_removed_memory_json_dataset_format() {
        assert!(ExternalDatasetFormat::parse("memory-json").is_err());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalDataset {
    pub name: String,
    pub path: String,
    pub format: ExternalDatasetFormat,
}

impl ExternalDataset {
    pub fn new(
        name: impl Into<String>,
        path: impl Into<String>,
        format: ExternalDatasetFormat,
    ) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            format,
        }
    }
}
