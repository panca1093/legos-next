use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode, header};
use axum::middleware::Next;

use crate::node::Config;

pub fn dir(config: &Config) -> Option<PathBuf> {
    dir_for(config, std::env::current_exe().ok().as_deref())
}

pub fn dir_for(config: &Config, exe: Option<&Path>) -> Option<PathBuf> {
    let beside = exe.and_then(Path::parent);
    config
        .web_dir
        .clone()
        .into_iter()
        .chain(std::env::var_os("STUDIO_WEB").map(PathBuf::from))
        .chain(beside.map(|bin| bin.join("web")))
        .chain(beside.map(|bin| bin.join("../share/studio/web")))
        .chain([PathBuf::from("web/dist")])
        .find(|dir| dir.join("index.html").is_file())
        .and_then(|dir| dir.canonicalize().ok())
}

// A layer, not `fallback`: the laravel router dispatches API routes through its own fallback.
pub fn mount(router: Router, root: PathBuf) -> Router {
    router.layer(axum::middleware::from_fn(
        move |req: Request<Body>, next: Next| {
            let root = root.clone();
            async move {
                let (method, path) = (req.method().clone(), req.uri().path().to_owned());
                let res = next.run(req).await;
                if res.status() == StatusCode::NOT_FOUND {
                    respond(&root, &method, &path).await.unwrap_or(res)
                } else {
                    res
                }
            }
        },
    ))
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn respond(root: &Path, method: &Method, path: &str) -> Option<Response<Body>> {
    let head = match *method {
        Method::GET => false,
        Method::HEAD => true,
        _ => return None,
    };
    if path == "/api" || path.starts_with("/api/") {
        return None;
    }
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments
        .iter()
        .any(|s| matches!(*s, "." | "..") || s.contains(['%', '\\', '\0']))
    {
        return None;
    }
    let candidate = segments.iter().fold(root.to_path_buf(), |p, s| p.join(s));
    let file = match candidate.canonicalize() {
        Ok(real) if real.starts_with(root) && real.is_file() => Some(real),
        _ => None,
    };
    let (file, spa) = match file {
        Some(file) => (file, false),
        None if segments.last().is_some_and(|s| s.contains('.')) => {
            return None;
        }
        None => (root.join("index.html"), true),
    };
    let Ok(bytes) = tokio::fs::read(&file).await else {
        return None;
    };
    let cache = if !spa && segments.first() == Some(&"assets") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Some(
        Response::builder()
            .header(header::CONTENT_TYPE, content_type(&file))
            .header(header::CACHE_CONTROL, cache)
            .header(header::CONTENT_LENGTH, bytes.len())
            .body(if head {
                Body::empty()
            } else {
                Body::from(bytes)
            })
            .expect("static response"),
    )
}
