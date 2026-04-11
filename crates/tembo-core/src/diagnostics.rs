use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticKind {
    BrokenLink,
    AmbiguousLink,
    CycleDetected,
    InvalidFrontmatter,
    OrphanedAsset,
    BrokenEntity,
    UnsupportedFile,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuildDiagnostic {
    pub severity: DiagnosticSeverity,
    pub kind: DiagnosticKind,
    pub source_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_target: Option<String>,
    pub message: String,
}

impl BuildDiagnostic {
    pub fn broken_link(source_path: String, raw_target: String) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            kind: DiagnosticKind::BrokenLink,
            source_path,
            raw_target: Some(raw_target.clone()),
            message: format!("unresolved wikilink target '{raw_target}'"),
        }
    }

    pub fn ambiguous_link(source_path: String, raw_target: String, candidates: usize) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            kind: DiagnosticKind::AmbiguousLink,
            source_path,
            raw_target: Some(raw_target.clone()),
            message: format!(
                "ambiguous wikilink target '{raw_target}' matched {candidates} candidates"
            ),
        }
    }

    pub fn invalid_frontmatter(source_path: String, message: String) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            kind: DiagnosticKind::InvalidFrontmatter,
            source_path,
            raw_target: None,
            message,
        }
    }

    pub fn cycle_detected(source_path: String, cycle_paths: &[String]) -> Self {
        let path_chain = cycle_paths.join(" -> ");
        Self {
            severity: DiagnosticSeverity::Warning,
            kind: DiagnosticKind::CycleDetected,
            source_path,
            raw_target: None,
            message: format!("cycle detected across resolved links: {path_chain}"),
        }
    }

    pub fn unsupported_file(source_path: String) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            kind: DiagnosticKind::UnsupportedFile,
            source_path,
            raw_target: None,
            message: "skipping unsupported file".to_string(),
        }
    }

    pub fn orphaned_asset(source_path: String) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            kind: DiagnosticKind::OrphanedAsset,
            source_path,
            raw_target: None,
            message: "asset is not referenced by any resolved link".to_string(),
        }
    }

    pub fn broken_entity(source_path: String, message: String) -> Self {
        Self {
            severity: DiagnosticSeverity::Error,
            kind: DiagnosticKind::BrokenEntity,
            source_path,
            raw_target: None,
            message,
        }
    }

    pub fn to_json_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            format!(
                "{{\"severity\":\"error\",\"kind\":\"invalid_frontmatter\",\"source_path\":\"{}\",\"message\":\"failed to serialize diagnostic\"}}",
                self.source_path
            )
        })
    }
}
