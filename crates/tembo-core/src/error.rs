use thiserror::Error;

#[derive(Debug, Error)]
pub enum TemboError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("yaml parse error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("invalid config file {path}: {message}")]
    InvalidConfig { path: String, message: String },
    #[error("datafusion error: {0}")]
    DataFusion(#[from] datafusion::error::DataFusionError),
    #[error("arrow error: {0}")]
    Arrow(#[from] datafusion::arrow::error::ArrowError),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("unsupported path outside vault root: {0}")]
    InvalidRelativePath(String),
    #[error("invalid vault operation: {0}")]
    InvalidVaultOperation(String),
    #[error("template error: {0}")]
    Template(String),
    #[error("invalid dataset spec: {0}")]
    InvalidDatasetSpec(String),
    #[error("unsupported external dataset format: {0}")]
    UnsupportedExternalDatasetFormat(String),
}

pub type Result<T> = std::result::Result<T, TemboError>;
