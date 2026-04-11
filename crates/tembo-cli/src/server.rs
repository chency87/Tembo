use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use tembo_core::{TemboError, VaultIndex};
use tiny_http::{Header, Request, Response, Server, StatusCode};

enum ResolvedRequest {
    File(PathBuf),
    Redirect(String),
    ApiSearch(String),
}

#[derive(Serialize)]
struct SearchResult {
    path: String,
    title: String,
    snippet: String,
}

pub(crate) fn serve_output_dir(
    output_dir: &Path,
    host: &str,
    port: u16,
    index: VaultIndex,
) -> Result<(), TemboError> {
    let address = format!("{host}:{port}");
    let server = Server::http(&address).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "failed to bind preview server at {address}: {error}"
        ))
    })?;

    println!("preview URL: http://{host}:{port}/");

    for request in server.incoming_requests() {
        respond(output_dir, &index, request);
    }

    Ok(())
}

fn respond(output_dir: &Path, index: &VaultIndex, request: Request) {
    let url = request.url().to_string();
    match resolve_request(output_dir, &url) {
        Some(ResolvedRequest::File(path)) => match File::open(&path) {
            Ok(file) => {
                let response = Response::from_file(file).with_header(content_type_header(&path));
                let _ = request.respond(response);
            }
            Err(_) => {
                let _ = request.respond(text_response(StatusCode(500), "internal server error"));
            }
        },
        Some(ResolvedRequest::Redirect(location)) => {
            let _ = request.respond(redirect_response(&location));
        }
        Some(ResolvedRequest::ApiSearch(query)) => {
            let results = perform_search(index, &query);
            let json = serde_json::to_string(&results).unwrap_or_else(|_| "[]".to_string());
            let response = Response::from_string(json).with_header(
                Header::from_bytes(b"Content-Type", b"application/json").expect("valid header"),
            );
            let _ = request.respond(response);
        }
        None => {
            let _ = request.respond(text_response(StatusCode(404), "not found"));
        }
    }
}

fn perform_search(index: &VaultIndex, query: &str) -> Vec<SearchResult> {
    let query_lower = query.to_lowercase();
    index
        .nodes
        .iter()
        .filter(|node| {
            node.title.to_lowercase().contains(&query_lower)
                || node
                    .content_raw
                    .as_ref()
                    .map(|c| c.to_lowercase().contains(&query_lower))
                    .unwrap_or(false)
        })
        .take(10)
        .map(|node| {
            let snippet = node
                .content_raw
                .as_ref()
                .and_then(|c| {
                    let lower = c.to_lowercase();
                    if let Some(idx) = lower.find(&query_lower) {
                        let start = idx.saturating_sub(40);
                        let end = std::cmp::min(c.len(), idx + query_lower.len() + 40);
                        Some(format!("...{}...", &c[start..end].replace('\n', " ")))
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| node.title.clone());

            SearchResult {
                path: node.path.clone(),
                title: node.title.clone(),
                snippet,
            }
        })
        .collect()
}

fn resolve_request(output_dir: &Path, url: &str) -> Option<ResolvedRequest> {
    if let Some(query) = url.strip_prefix("/api/search?q=") {
        let decoded = urlencoding::decode(query).unwrap_or_default().into_owned();
        return Some(ResolvedRequest::ApiSearch(decoded));
    }

    let relative = normalized_relative_path(url)?;
    if relative.as_os_str().is_empty() {
        let index_path = output_dir.join("index.html");
        if index_path.is_file() {
            return Some(ResolvedRequest::File(index_path));
        }
        if let Some(entrypoint) = fallback_html_entrypoint(output_dir) {
            return Some(ResolvedRequest::Redirect(format!(
                "/{}",
                entrypoint.to_string_lossy().replace('\\', "/")
            )));
        }
        return None;
    }

    let mut candidates = vec![relative.clone()];
    if relative.extension().is_none() {
        candidates.push(relative.with_extension("html"));
    }

    candidates
        .into_iter()
        .map(|candidate| output_dir.join(candidate))
        .find(|path| path.is_file())
        .map(ResolvedRequest::File)
}

fn fallback_html_entrypoint(output_dir: &Path) -> Option<PathBuf> {
    let mut top_level = Vec::new();
    let mut nested = Vec::new();

    for entry in fs::read_dir(output_dir).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        let file_type = entry.file_type().ok()?;

        if file_type.is_file() {
            if path.extension().and_then(|ext| ext.to_str()) == Some("html") {
                top_level.push(PathBuf::from(entry.file_name()));
            }
            continue;
        }

        if file_type.is_dir() {
            collect_html_paths(output_dir, &path, &mut nested)?;
        }
    }

    top_level.sort();
    nested.sort();
    top_level
        .into_iter()
        .next()
        .or_else(|| nested.into_iter().next())
}

fn collect_html_paths(
    output_dir: &Path,
    directory: &Path,
    results: &mut Vec<PathBuf>,
) -> Option<()> {
    for entry in fs::read_dir(directory).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        let file_type = entry.file_type().ok()?;

        if file_type.is_dir() {
            collect_html_paths(output_dir, &path, results)?;
        } else if file_type.is_file()
            && path.extension().and_then(|ext| ext.to_str()) == Some("html")
        {
            let relative = path.strip_prefix(output_dir).ok()?.to_path_buf();
            results.push(relative);
        }
    }

    Some(())
}

fn normalized_relative_path(url: &str) -> Option<PathBuf> {
    let request_path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_start_matches('/');
    let path = Path::new(request_path);
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    Some(normalized)
}

fn content_type_header(path: &Path) -> Header {
    let value = match path.extension().and_then(|ext| ext.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };

    Header::from_bytes(b"Content-Type", value.as_bytes()).expect("valid content type header")
}

fn text_response(status: StatusCode, body: &'static str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_status_code(status)
}

fn redirect_response(location: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes(b"Location", location.as_bytes()).expect("valid location");
    Response::from_string("")
        .with_status_code(StatusCode(302))
        .with_header(header)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use tempfile::tempdir;

    use super::{
        ResolvedRequest, content_type_header, fallback_html_entrypoint, normalized_relative_path,
        resolve_request,
    };

    #[test]
    fn resolves_root_to_index_html() {
        let output = tempdir().expect("output tempdir");
        fs::write(output.path().join("index.html"), "<h1>home</h1>").expect("write index");

        let resolved = resolve_request(output.path(), "/").expect("resolve root");

        match resolved {
            ResolvedRequest::File(path) => assert_eq!(path, output.path().join("index.html")),
            ResolvedRequest::Redirect(_) => panic!("root should serve index.html directly"),
            ResolvedRequest::ApiSearch(_) => panic!("root should not be an API search"),
        }
    }

    #[test]
    fn resolves_extensionless_requests_to_html_pages() {
        let output = tempdir().expect("output tempdir");
        fs::create_dir_all(output.path().join("notes")).expect("notes dir");
        fs::write(output.path().join("notes/alpha.html"), "<h1>alpha</h1>").expect("write page");

        let resolved =
            resolve_request(output.path(), "/notes/alpha?view=preview").expect("resolve page");

        match resolved {
            ResolvedRequest::File(path) => {
                assert_eq!(path, output.path().join("notes/alpha.html"));
            }
            ResolvedRequest::Redirect(_) => panic!("page requests should not redirect"),
            ResolvedRequest::ApiSearch(_) => panic!("page request should not be an API search"),
        }
    }

    #[test]
    fn rejects_parent_directory_traversal() {
        assert!(normalized_relative_path("/../../etc/passwd").is_none());
    }

    #[test]
    fn preserves_direct_asset_requests() {
        let output = tempdir().expect("output tempdir");
        fs::create_dir_all(output.path().join("_tembo")).expect("asset dir");
        fs::write(output.path().join("_tembo/theme-paper.css"), "body{}").expect("write css");

        let resolved =
            resolve_request(output.path(), "/_tembo/theme-paper.css").expect("resolve asset");

        match resolved {
            ResolvedRequest::File(path) => {
                assert_eq!(path, output.path().join("_tembo/theme-paper.css"));
            }
            ResolvedRequest::Redirect(_) => panic!("asset requests should not redirect"),
            ResolvedRequest::ApiSearch(_) => panic!("asset request should not be an API search"),
        }
    }

    #[test]
    fn infers_common_content_types() {
        let header = content_type_header(Path::new("notes/alpha.html"));

        assert_eq!(header.field.as_str(), "Content-Type");
        assert_eq!(header.value.as_str(), "text/html; charset=utf-8");
    }

    #[test]
    fn redirects_root_to_first_top_level_html_when_index_is_missing() {
        let output = tempdir().expect("output tempdir");
        fs::write(output.path().join("about.html"), "<h1>about</h1>").expect("write page");
        fs::create_dir_all(output.path().join("notes")).expect("notes dir");
        fs::write(output.path().join("notes/alpha.html"), "<h1>alpha</h1>").expect("write page");

        let fallback = fallback_html_entrypoint(output.path()).expect("fallback entrypoint");
        let resolved = resolve_request(output.path(), "/").expect("resolve root");

        assert_eq!(fallback, Path::new("about.html"));
        match resolved {
            ResolvedRequest::Redirect(location) => assert_eq!(location, "/about.html"),
            ResolvedRequest::File(_) => panic!("root fallback should redirect"),
            ResolvedRequest::ApiSearch(_) => panic!("root fallback should not be an API search"),
        }
    }

    #[test]
    fn redirects_root_to_nested_html_when_no_top_level_entry_exists() {
        let output = tempdir().expect("output tempdir");
        fs::create_dir_all(output.path().join("notes")).expect("notes dir");
        fs::write(output.path().join("notes/alpha.html"), "<h1>alpha</h1>").expect("write page");

        let fallback = fallback_html_entrypoint(output.path()).expect("fallback entrypoint");
        let resolved = resolve_request(output.path(), "/").expect("resolve root");

        assert_eq!(fallback, Path::new("notes/alpha.html"));
        match resolved {
            ResolvedRequest::Redirect(location) => assert_eq!(location, "/notes/alpha.html"),
            ResolvedRequest::File(_) => panic!("root fallback should redirect"),
            ResolvedRequest::ApiSearch(_) => panic!("root fallback should not be an API search"),
        }
    }
}
