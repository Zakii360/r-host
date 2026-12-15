use std::{
    cmp,
    io::SeekFrom,
    path::{Component, Path, PathBuf},
    time::Instant,
};

use axum::{
    body::Body,
    extract::State,
    http::{
        header::{self, HeaderValue, CONTENT_RANGE, CONTENT_TYPE, LAST_MODIFIED},
        Method, Request, Response, StatusCode,
    },
    middleware::{self, Next},
    Router,
};
use chrono::{DateTime, Utc};
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncSeekExt},
};
use tokio_util::io::ReaderStream;
use tower_http::{
    compression::{predicate::DefaultPredicate, CompressionLayer, Predicate},
    cors::CorsLayer,
};

#[derive(Clone, Debug)]
pub struct AppState {
    pub root: PathBuf,
    pub file: Option<PathBuf>,
}

struct Entry {
    name: String,
    href: String,
    is_dir: bool,
    size: u64,
    modified: String,
}

pub fn build_app(state: AppState, cors_enabled: bool) -> Router {
    let compression = CompressionLayer::new()
        .gzip(true)
        .br(true)
        .compress_when(DefaultPredicate::new().and(
            |status: StatusCode, _version: axum::http::Version, headers: &axum::http::HeaderMap, _extensions: &axum::http::Extensions| {
                status == StatusCode::OK && !headers.contains_key(CONTENT_RANGE)
            },
        ));

    let app = Router::new()
        .fallback(serve_request)
        .with_state(state)
        .layer(middleware::from_fn(log_requests))
        .layer(compression);

    if cors_enabled {
        app.layer(CorsLayer::permissive())
    } else {
        app
    }
}

#[axum::debug_handler]
async fn serve_request(
    State(state): State<AppState>,
    request: Request<Body>,
) -> Response<Body> {
    let method = request.method().clone();
    if method != Method::GET && method != Method::HEAD {
        let mut response = plain_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
        response.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_static("GET, HEAD"),
        );
        return response;
    }

    let uri_path = request.uri().path().to_owned();
    let has_trailing_slash = uri_path.ends_with('/');
    let query = request.uri().query().map(str::to_owned);
    let requested_range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    drop(request);

    let decoded = match percent_decode_str(&uri_path).decode_utf8() {
        Ok(path) => path,
        Err(_) => return plain_response(StatusCode::BAD_REQUEST, "Invalid URL path"),
    };
    if decoded.contains('\0') || decoded.contains('\\') {
        return not_found();
    }

    if let Some(file) = &state.file {
        let filename = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let named_route = filename.map(|name| format!("/{name}"));
        if decoded.as_ref() != "/" && named_route.as_deref() != Some(decoded.as_ref()) {
            return not_found();
        }
        let metadata = match fs::metadata(file).await {
            Ok(metadata) if metadata.is_file() => metadata,
            _ => return not_found(),
        };
        return serve_file(file, metadata, requested_range, &method).await;
    }

    let relative = decoded.trim_start_matches('/');
    let relative_path = Path::new(relative);
    if relative_path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return not_found();
    }

    let requested = state.root.join(relative_path);
    let path = match fs::canonicalize(requested).await {
        Ok(path) if path.starts_with(&state.root) => path,
        _ => return not_found(),
    };
    let metadata = match fs::metadata(&path).await {
        Ok(metadata) => metadata,
        Err(_) => return not_found(),
    };

    if metadata.is_dir() {
        if !has_trailing_slash {
            let mut location = format!("{uri_path}/");
            if let Some(query) = query {
                location.push('?');
                location.push_str(&query);
            }
            let mut response = Response::new(Body::empty());
            *response.status_mut() = StatusCode::PERMANENT_REDIRECT;
            set_header(response.headers_mut(), header::LOCATION, &location);
            return response;
        }

        let index = path.join("index.html");
        if let Ok(index) = fs::canonicalize(index).await {
            if index.starts_with(&state.root) {
                if let Ok(index_metadata) = fs::metadata(&index).await {
                    if index_metadata.is_file() {
                        return serve_file(&index, index_metadata, requested_range.clone(), &method).await;
                    }
                }
            }
        }

        return match render_directory(&state.root, &path, relative).await {
            Ok(html) => {
                let length = html.len();
                let mut response = Response::new(Body::from(html));
                *response.status_mut() = StatusCode::OK;
                response.headers_mut().insert(
                    CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                );
                set_header(response.headers_mut(), header::CONTENT_LENGTH, &length.to_string());
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-cache"),
                );
                if method == Method::HEAD {
                    *response.body_mut() = Body::empty();
                }
                response
            }
            Err(_) => plain_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Unable to read directory",
            ),
        };
    }

    if !metadata.is_file() {
        return not_found();
    }
    serve_file(&path, metadata, requested_range, &method).await
}

async fn serve_file(
    path: &Path,
    metadata: std::fs::Metadata,
    requested_range: Option<String>,
    method: &Method,
) -> Response<Body> {
    let size = metadata.len();
    let range = match requested_range.as_deref() {
        Some(value) => match parse_range(value, size) {
            Ok(range) => range,
            Err(()) => {
                let mut response = plain_response(
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    "Range not satisfiable",
                );
                set_header(
                    response.headers_mut(),
                    CONTENT_RANGE,
                    &format!("bytes */{size}"),
                );
                return response;
            }
        },
        None => None,
    };

    let (start, end, status) = match range {
        Some((start, end)) => (start, end, StatusCode::PARTIAL_CONTENT),
        None => (0, size.saturating_sub(1), StatusCode::OK),
    };
    let length = if size == 0 { 0 } else { end - start + 1 };

    let mut response = if *method == Method::HEAD || size == 0 {
        Response::new(Body::empty())
    } else {
        let mut file = match fs::File::open(path).await {
            Ok(file) => file,
            Err(_) => return not_found(),
        };
        if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
            return plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Unable to seek file");
        }
        Response::new(Body::from_stream(ReaderStream::new(file.take(length))))
    };

    *response.status_mut() = status;
    let content_type = mime_guess::from_path(path).first_or_octet_stream();
    if let Ok(value) = HeaderValue::from_str(content_type.as_ref()) {
        response.headers_mut().insert(CONTENT_TYPE, value);
    }
    set_header(response.headers_mut(), header::CONTENT_LENGTH, &length.to_string());
    response.headers_mut().insert(
        header::ACCEPT_RANGES,
        HeaderValue::from_static("bytes"),
    );
    if let Ok(modified) = metadata.modified() {
        set_header(
            response.headers_mut(),
            LAST_MODIFIED,
            &httpdate::fmt_http_date(modified),
        );
    }
    if status == StatusCode::PARTIAL_CONTENT {
        set_header(
            response.headers_mut(),
            CONTENT_RANGE,
            &format!("bytes {start}-{end}/{size}"),
        );
    }
    response
}

fn parse_range(value: &str, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let value = value.strip_prefix("bytes=").ok_or(())?;
    if value.contains(',') {
        return Ok(None);
    }
    let (start, end) = value.split_once('-').ok_or(())?;
    if size == 0 {
        return Err(());
    }
    if start.is_empty() {
        let suffix = end.parse::<u64>().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        return Ok(Some((size.saturating_sub(suffix), size - 1)));
    }
    let start = start.parse::<u64>().map_err(|_| ())?;
    if start >= size {
        return Err(());
    }
    let end = if end.is_empty() {
        size - 1
    } else {
        let end = end.parse::<u64>().map_err(|_| ())?;
        if end < start {
            return Err(());
        }
        cmp::min(end, size - 1)
    };
    Ok(Some((start, end)))
}

async fn render_directory(
    root: &Path,
    directory: &Path,
    relative: &str,
) -> std::io::Result<String> {
    let mut read_dir = fs::read_dir(directory).await?;
    let mut entries = Vec::new();

    while let Some(entry) = read_dir.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let entry_path = entry.path();
        let path = match fs::canonicalize(entry_path).await {
            Ok(path) if path.starts_with(root) => path,
            _ => continue,
        };
        let metadata = match fs::metadata(path).await {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let is_dir = metadata.is_dir();
        let encoded = utf8_percent_encode(&name, NON_ALPHANUMERIC).to_string();
        let href = if is_dir { format!("{encoded}/") } else { encoded };
        let modified = metadata
            .modified()
            .ok()
            .map(|time| {
                let time: DateTime<Utc> = time.into();
                time.format("%Y-%m-%d %H:%M:%S UTC").to_string()
            })
            .unwrap_or_else(|| "—".to_owned());

        entries.push(Entry {
            name,
            href,
            is_dir,
            size: metadata.len(),
            modified,
        });
    }

    entries.sort_by(|left, right| {
        right.is_dir.cmp(&left.is_dir).then_with(|| {
            left.name.to_lowercase().cmp(&right.name.to_lowercase())
        })
    });

    let display_path = if relative.is_empty() { "/" } else { relative };
    let title = escape_html(display_path);
    let mut rows = String::new();
    if !relative.is_empty() {
        rows.push_str(
            r#"<tr><td class="name"><span class="icon">↰</span><a href="../">Parent directory</a></td><td class="size">—</td><td class="modified">—</td></tr>"#,
        );
    }
    for entry in entries {
        let icon = if entry.is_dir { "📁" } else { "📄" };
        let name = escape_html(&entry.name);
        let href = escape_html(&entry.href);
        let size = if entry.is_dir { "—".to_owned() } else { format_size(entry.size) };
        rows.push_str(&format!(
            "<tr><td class=\"name\"><span class=\"icon\">{icon}</span><a href=\"{href}\">{name}{}</a></td><td class=\"size\">{size}</td><td class=\"modified\">{}</td></tr>",
            if entry.is_dir { "/" } else { "" },
            escape_html(&entry.modified),
        ));
    }

    Ok(format!(
        r#"<!doctype html>
<html lang="en"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light dark"><title>Index of {title}</title>
<style>
:root{{color-scheme:light dark;font-family:ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif;background:#f6f7f9;color:#172033}}
@media(prefers-color-scheme:dark){{:root{{background:#0d1117;color:#e6edf3}}}}
*{{box-sizing:border-box}}body{{margin:0;padding:48px 22px}}main{{max-width:980px;margin:0 auto}}
.top{{display:flex;justify-content:space-between;align-items:end;gap:20px;margin-bottom:22px}}
h1{{margin:0;font-size:clamp(1.5rem,4vw,2rem);letter-spacing:-.04em}}
.sub,.count{{color:#7a8494}}.sub{{font-size:.9rem;margin-top:7px;overflow-wrap:anywhere}}
.count{{font-size:.85rem;white-space:nowrap}}.panel{{border:1px solid #dce1e8;border-radius:13px;overflow:hidden;background:rgba(255,255,255,.78)}}
@media(prefers-color-scheme:dark){{.panel{{background:#151b23;border-color:#303944}}}}
table{{width:100%;border-collapse:collapse;text-align:left}}th{{padding:13px 17px;color:#7a8494;font-size:.72rem;font-weight:650;text-transform:uppercase;letter-spacing:.07em;background:rgba(120,130,145,.06)}}
td{{padding:13px 17px;border-top:1px solid rgba(125,135,150,.15);font-size:.9rem}}tr:hover td{{background:rgba(125,145,175,.07)}}
a{{color:inherit;text-decoration:none}}a:hover{{color:#3685ed;text-decoration:underline;text-underline-offset:3px}}
.name{{min-width:240px}}.icon{{display:inline-block;width:27px;font-size:1rem}}.size,.modified{{color:#778294;white-space:nowrap;font-variant-numeric:tabular-nums}}
.footer{{color:#8b95a4;font-size:.78rem;text-align:right;margin-top:14px}}
@media(max-width:640px){{body{{padding:28px 12px}}.modified,th.modified{{display:none}}td,th{{padding:12px 10px}}.size{{text-align:right}}.name{{min-width:0}}}}
</style></head><body><main>
<header class="top"><div><h1>Index of {title}</h1><div class="sub">Browse files and folders on this server</div></div><div class="count">{count} items</div></header>
<section class="panel"><table><thead><tr><th>Name</th><th class="size">Size</th><th class="modified">Last modified</th></tr></thead><tbody>{rows}</tbody></table></section>
<div class="footer">Served by r-host</div></main></body></html>"#,
        count = rows.matches("<tr>").count(),
    ))
}

fn format_size(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn plain_response(status: StatusCode, message: &str) -> Response<Body> {
    let mut response = Response::new(Body::from(message.to_owned()));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn not_found() -> Response<Body> {
    plain_response(StatusCode::NOT_FOUND, "Not found")
}

fn set_header(
    headers: &mut axum::http::HeaderMap,
    name: axum::http::header::HeaderName,
    value: &str,
) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

async fn log_requests(request: Request<Body>, next: Next) -> Response<Body> {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = Instant::now();
    let response = next.run(request).await;
    let elapsed = started.elapsed();
    let code = response.status().as_u16();

    let color = if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        match code {
            200..=299 => "\x1b[32m",
            300..=399 => "\x1b[36m",
            400..=499 => "\x1b[33m",
            _ => "\x1b[31m",
        }
    } else {
        ""
    };
    let reset = if color.is_empty() { "" } else { "\x1b[0m" };
    let latency = if elapsed.as_millis() == 0 {
        format!("{}µs", elapsed.as_micros())
    } else {
        format!("{:.2}ms", elapsed.as_secs_f64() * 1000.0)
    };
    println!("{color}{code}{reset}  {:<7} {:<40} {latency}", method, truncate(&path, 40));
    response
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.chars().take(max_chars.saturating_sub(1)).collect::<String>())
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::{build_app, AppState};
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use std::error::Error;
    use tower::ServiceExt;

    #[tokio::test]
    async fn serves_files_and_returns_404_for_missing_paths() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        tokio::fs::write(directory.path().join("hello.txt"), b"hello from r-host").await?;
        let root = tokio::fs::canonicalize(directory.path()).await?;
        let app = build_app(AppState { root, file: None }, false);

        let request = Request::builder().uri("/hello.txt").body(Body::empty())?;
        let response = app.clone().oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await?;
        assert_eq!(&body[..], b"hello from r-host");

        let request = Request::builder().uri("/missing.txt").body(Body::empty())?;
        let response = app.oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        Ok(())
    }

    #[tokio::test]
    async fn lists_directory_and_sets_head_content_length() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        tokio::fs::write(directory.path().join("hello.txt"), b"hello").await?;
        tokio::fs::create_dir(directory.path().join("assets")).await?;
        let root = tokio::fs::canonicalize(directory.path()).await?;
        let app = build_app(AppState { root, file: None }, false);

        let request = Request::builder().uri("/").body(Body::empty())?;
        let response = app.clone().oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let length = response.headers().get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<usize>().ok());
        let body = to_bytes(response.into_body(), usize::MAX).await?;
        let html = String::from_utf8_lossy(&body);
        assert!(html.contains("hello.txt"));
        assert!(html.contains("assets/"));
        assert_eq!(length, Some(body.len()));

        let request = Request::builder().method("HEAD").uri("/").body(Body::empty())?;
        let response = app.oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-length").and_then(|value| value.to_str().ok()),
            length.map(|value| value.to_string()).as_deref()
        );
        let body = to_bytes(response.into_body(), usize::MAX).await?;
        assert!(body.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn streams_single_byte_ranges() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        tokio::fs::write(directory.path().join("video.bin"), b"0123456789").await?;
        let root = tokio::fs::canonicalize(directory.path()).await?;
        let app = build_app(AppState { root, file: None }, false);

        let request = Request::builder()
            .uri("/video.bin")
            .header("range", "bytes=2-5")
            .body(Body::empty())?;
        let response = app.oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers().get("content-range").and_then(|value| value.to_str().ok()),
            Some("bytes 2-5/10")
        );
        let body = to_bytes(response.into_body(), usize::MAX).await?;
        assert_eq!(&body[..], b"2345");
        Ok(())
    }
    #[tokio::test]
    async fn serves_only_the_selected_file_in_single_file_mode() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let selected = directory.path().join("selected.txt");
        tokio::fs::write(&selected, b"only this file").await?;
        tokio::fs::write(directory.path().join("sibling.txt"), b"not public").await?;
        let root = tokio::fs::canonicalize(directory.path()).await?;
        let file = tokio::fs::canonicalize(selected).await?;
        let app = build_app(
            AppState {
                root,
                file: Some(file),
            },
            false,
        );

        let request = Request::builder().uri("/").body(Body::empty())?;
        let response = app.clone().oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await?;
        assert_eq!(&body[..], b"only this file");

        let request = Request::builder().uri("/sibling.txt").body(Body::empty())?;
        let response = app.oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        Ok(())
    }

}