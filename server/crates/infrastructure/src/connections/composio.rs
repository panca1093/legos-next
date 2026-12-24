//! The Composio service, and the key to it, which is kept sealed in the data folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use application::connections::Apps;
use domain::connections::catalog;
use domain::connections::{conflict, invalid};
use domain::{Error, Kind, Result};
use reqwest::StatusCode;
use serde_json::{Value, json};

use super::secrets::{open, seal};
use crate::db::internal;

const DEFAULT_BASE: &str = "https://backend.composio.dev/api/v3.1";
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn base() -> &'static str {
    static BASE: OnceLock<String> = OnceLock::new();
    BASE.get_or_init(|| {
        std::env::var("LEGOS_COMPOSIO_BASE").unwrap_or_else(|_| DEFAULT_BASE.into())
    })
}

pub fn session_url() -> &'static Mutex<HashMap<PathBuf, String>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn key_file(data: &Path) -> std::path::PathBuf {
    data.join("composio.key")
}

pub fn read_key(data: &Path) -> Option<String> {
    let sealed = std::fs::read_to_string(key_file(data)).ok()?;
    open(data, "composio:key", sealed.trim()).ok()
}

pub fn write_key(data: &Path, key: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let sealed = seal(data, "composio:key", key)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(key_file(data))
        .map_err(internal)?;
    file.write_all(sealed.as_bytes()).map_err(internal)?;
    session_url().lock().unwrap().remove(data);
    Ok(())
}

const STUDIO_USER: &str = "legos-studio";

fn engine(detail: impl Into<String>) -> Error {
    Error::new(Kind::Engine, detail)
}

fn unreadable() -> Error {
    engine("Composio sent an answer Studio couldn’t read.")
}

async fn call(
    base: &str,
    key: &str,
    method: reqwest::Method,
    path: &str,
    payload: Option<Value>,
) -> Result<Value> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(internal)?;
    let mut request = client
        .request(method, format!("{base}{path}"))
        .header("x-api-key", key);
    if let Some(payload) = payload {
        request = request.json(&payload);
    }
    let response = request
        .send()
        .await
        .map_err(|_| engine("Composio didn’t answer. Check your connection."))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    match status {
        s if s.is_success() => serde_json::from_str(&text).map_err(|_| unreadable()),
        StatusCode::UNAUTHORIZED => Err(conflict("Composio rejected the key.")),
        StatusCode::NOT_FOUND => Err(Error::not_found()),
        s => Err(engine(format!("Composio answered {}.", s.as_u16()))),
    }
}

fn urlencode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

pub async fn set_key(data: &Path, base: &str, key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() || key.len() > 512 {
        return Err(invalid("key must contain 1–512 characters"));
    }
    if let Err(error) = call(base, key, reqwest::Method::GET, "/toolkits?limit=1", None).await {
        return Err(if error.kind == Kind::InvalidTransition {
            invalid("Composio rejected this key.")
        } else {
            error
        });
    }
    write_key(data, key)
}

pub fn clear_key(data: &Path) -> Result<()> {
    match std::fs::remove_file(key_file(data)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(Error::internal()),
    }
    session_url().lock().unwrap().remove(data);
    Ok(())
}

/// A page of apps: with a key all of Composio's, without one the curated ones.
pub async fn list_apps(
    data: &Path,
    base: &str,
    query: &str,
    cursor: &str,
    limit: usize,
) -> Result<Apps> {
    let Some(key) = read_key(data) else {
        return Ok(Apps {
            has_key: false,
            items: catalog::curated(query, limit),
            next_cursor: None,
        });
    };
    let mut path = format!("/toolkits?sort_by=usage&limit={limit}");
    for (name, value) in [("search", query.trim()), ("cursor", cursor)] {
        if !value.is_empty() {
            path.push_str(&format!("&{name}={}", urlencode(value)));
        }
    }
    let page = call(base, &key, reqwest::Method::GET, &path, None).await?;
    let items = page["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|app| {
            app["slug"]
                .as_str()
                .is_some_and(|slug| slug != "composio" && !catalog::has_direct_route(slug))
        })
        .map(|app| {
            let slug = app["slug"].as_str().unwrap_or_default();
            catalog::composio_app(
                slug,
                app["name"].as_str().unwrap_or(slug),
                app["meta"]["description"].as_str().unwrap_or_default(),
                app["meta"]["logo"].as_str(),
            )
        })
        .collect();
    Ok(Apps {
        has_key: true,
        items,
        next_cursor: page["next_cursor"].as_str().map(Into::into),
    })
}

async fn create_session(base: &str, key: &str) -> Result<(String, String)> {
    let payload = json!({
        "user_id": STUDIO_USER,
        "manage_connections": {"enable": false},
        "workbench": {"enable": false},
    });
    let session = call(
        base,
        key,
        reqwest::Method::POST,
        "/tool_router/session",
        Some(payload),
    )
    .await?;
    match (
        session["session_id"].as_str(),
        session["mcp"]["url"].as_str(),
    ) {
        (Some(id), Some(url)) => Ok((id.into(), url.into())),
        _ => Err(unreadable()),
    }
}

/// The page on which the owner connects one app.
pub async fn connect(data: &Path, base: &str, slug: &str) -> Result<String> {
    let Some(key) = read_key(data) else {
        return Err(conflict("Save a Composio key first."));
    };
    let (session, _) = create_session(base, &key).await?;
    let link = call(
        base,
        &key,
        reqwest::Method::POST,
        &format!("/tool_router/session/{}/link", urlencode(&session)),
        Some(json!({"toolkit": slug})),
    )
    .await?;
    let url = link["redirect_url"].as_str().ok_or_else(unreadable)?;
    Ok(url.into())
}

pub async fn session_upstream(data: &Path) -> Option<(String, Vec<(String, String)>)> {
    let key = read_key(data)?;
    let cached = session_url().lock().unwrap().get(data).cloned();
    let url = match cached {
        Some(url) => url,
        None => {
            let (_, url) = create_session(base(), &key).await.ok()?;
            session_url()
                .lock()
                .unwrap()
                .insert(data.to_path_buf(), url.clone());
            url
        }
    };
    Some((url, vec![("x-api-key".into(), key)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::{Json, Router as AxumRouter, extract::Path as AxPath, http::HeaderMap, routing};

    async fn toolkits(headers: HeaderMap) -> (StatusCode, Json<Value>) {
        if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("good-key") {
            return (StatusCode::UNAUTHORIZED, Json(json!({})));
        }
        let items = json!([
            {"slug":"composio","name":"Composio"},
            {"slug":"github","name":"GitHub","meta":{"description":"Repos","logo":"https://l/g.png"}},
            {"slug":"notion","name":"Notion"}
        ]);
        (
            StatusCode::OK,
            Json(json!({"items": items, "next_cursor": "c2"})),
        )
    }

    async fn serve() -> String {
        let app = AxumRouter::new()
            .route("/toolkits", routing::get(toolkits))
            .route(
                "/tool_router/session",
                routing::post(|Json(body): Json<Value>| async move {
                    assert_eq!(body["workbench"]["enable"], false);
                    let user = body["user_id"].as_str().unwrap().to_string();
                    Json(json!({"session_id": "s1", "mcp": {"url": format!("http://mcp.test/{user}")}}))
                }),
            )
            .route(
                "/tool_router/session/{id}/link",
                routing::post(|AxPath(id): AxPath<String>, Json(body): Json<Value>| async move {
                    let slug = body["toolkit"].as_str().unwrap().to_string();
                    Json(json!({"redirect_url": format!("https://connect.test/{id}/{slug}"), "connected_account_id": "ca"}))
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        #[allow(clippy::disallowed_methods)] // plain tokio test server, no app context
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    fn data_dir() -> tempfile::TempDir {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(data.path().join("secret.key"), [7_u8; 32]).unwrap();
        data
    }

    #[tokio::test]
    async fn key_lifecycle_lists_connects_and_never_leaks_the_key() {
        let (dir, base) = (data_dir(), serve().await);
        let data = dir.path();

        let apps = async |query: &str| json!(list_apps(data, &base, query, "", 30).await.unwrap());
        let before = apps("").await;
        assert_eq!(before["has_key"], false);
        assert_eq!(
            before["items"].as_array().unwrap().len(),
            catalog::COMPOSIO.len()
        );
        let hit = apps("HUB").await;
        assert_eq!(hit["items"][0]["id"], "composio:hubspot");
        assert_eq!(
            connect(data, &base, "notion").await.unwrap_err().kind,
            Kind::InvalidTransition
        );

        let rejected = set_key(data, &base, "bad-key").await.unwrap_err();
        assert_eq!(rejected.kind, Kind::Validation);
        assert!(!key_file(data).exists());
        assert!(set_key(data, &base, "  ").await.is_err());

        set_key(data, &base, "good-key").await.unwrap();
        assert!(
            !std::fs::read_to_string(key_file(data))
                .unwrap()
                .contains("good-key")
        );

        let after = apps("").await;
        assert_eq!(after["has_key"], true);
        let ids: Vec<&str> = after["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["composio:github"]);
        assert_eq!(after["items"][0]["logo"], "https://l/g.png");
        assert_eq!(after["next_cursor"], "c2");
        assert!(!after.to_string().contains("good-key"));

        let linked = connect(data, &base, "github").await.unwrap();
        assert_eq!(linked, "https://connect.test/s1/github");

        let (_, url) = create_session(&base, "good-key").await.unwrap();
        assert_eq!(url, "http://mcp.test/legos-studio");

        clear_key(data).unwrap();
        assert!(read_key(data).is_none());
        assert_eq!(apps("").await["has_key"], false);
        assert!(session_upstream(data).await.is_none());

        write_key(data, "good-key").unwrap();
        session_url()
            .lock()
            .unwrap()
            .insert(data.into(), "http://mcp.test/x".into());
        let (url, headers) = session_upstream(data).await.unwrap();
        assert_eq!(url, "http://mcp.test/x");
        assert_eq!(headers, [("x-api-key".to_string(), "good-key".to_string())]);
    }

    #[tokio::test]
    async fn saved_key_that_composio_later_rejects_is_a_conflict_without_the_key() {
        let (dir, base) = (data_dir(), serve().await);
        write_key(dir.path(), "revoked").unwrap();
        let error = list_apps(dir.path(), &base, "", "", 5).await.unwrap_err();
        assert_eq!(error.kind, Kind::InvalidTransition);
        assert!(!error.detail.contains("revoked"));
    }
}
