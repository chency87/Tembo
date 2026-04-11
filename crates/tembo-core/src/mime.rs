use crate::domain::EntityType;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileKind {
    Markdown,
    Pdf,
    Image,
    Unsupported,
}

pub(crate) fn classify(path: &str) -> (FileKind, String, EntityType) {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" => (
            FileKind::Markdown,
            "text/markdown".to_string(),
            EntityType::Note,
        ),
        "pdf" => (
            FileKind::Pdf,
            "application/pdf".to_string(),
            EntityType::Asset,
        ),
        "png" => (FileKind::Image, "image/png".to_string(), EntityType::Asset),
        "jpg" | "jpeg" => (FileKind::Image, "image/jpeg".to_string(), EntityType::Asset),
        "svg" => (
            FileKind::Image,
            "image/svg+xml".to_string(),
            EntityType::Asset,
        ),
        _ => (
            FileKind::Unsupported,
            "application/octet-stream".to_string(),
            EntityType::Asset,
        ),
    }
}
