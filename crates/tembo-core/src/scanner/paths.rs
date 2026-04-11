use crate::error::{Result, TemboError};
use std::path::Path;

pub(crate) fn relative_path(root: &Path, path: &Path) -> Result<String> {
    path.strip_prefix(root)
        .map_err(|_| TemboError::InvalidRelativePath(path.display().to_string()))
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
}

pub(crate) fn is_ignored_infrastructure_path(relative_path: &str) -> bool {
    matches!(
        relative_path.split('/').next(),
        Some(".tembo") | Some(".git")
    )
}
