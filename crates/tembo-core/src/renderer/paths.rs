use std::path::{Component, Path, PathBuf};

pub(crate) fn note_output_path(note_path: &str) -> PathBuf {
    let mut output = PathBuf::from(note_path);
    output.set_extension("html");
    output
}

pub(crate) fn relative_href(from: &Path, to: &Path) -> String {
    let from_components = normalized_components(from.parent().unwrap_or_else(|| Path::new("")));
    let to_components = normalized_components(to);

    let mut shared = 0usize;
    while shared < from_components.len()
        && shared < to_components.len()
        && from_components[shared] == to_components[shared]
    {
        shared += 1;
    }

    let mut result = PathBuf::new();
    for _ in shared..from_components.len() {
        result.push("..");
    }
    for component in &to_components[shared..] {
        result.push(component);
    }

    let rendered = result.to_string_lossy().replace('\\', "/");
    if rendered.is_empty() {
        ".".to_string()
    } else {
        rendered
    }
}

fn normalized_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}
