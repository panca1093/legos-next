use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use axum::http::StatusCode;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    connectors::{COMPOSIO as CURATED, has_direct_route},
    http::{self, Error, Result, body, device, json_response},
    mcp::{self, open_secret, seal_secret},
    store::{self, field},
};

const DEFAULT_BASE: &str = "https://backend.composio.dev/api/v3.1";
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn routes(route: &mut Router) {
    route.put("/composio/key", set_key_route);
    route.delete("/composio/key", delete_key_route);
    route.get("/composio/apps", apps_route);
    route.post("/composio/apps/{slug}/connect", connect_route);
}

fn base() -> &'static str {
    static BASE: OnceLock<String> = OnceLock::new();
    BASE.get_or_init(|| {
        std::env::var("LEGOS_COMPOSIO_BASE").unwrap_or_else(|_| DEFAULT_BASE.into())
    })
}

pub(crate) fn session_url() -> &'static Mutex<HashMap<PathBuf, String>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn key_file(data: &Path) -> std::path::PathBuf {
    data.join("composio.key")
}

pub(crate) fn read_key(data: &Path) -> Option<String> {
    let sealed = std::fs::read_to_string(key_file(data)).ok()?;
    open_secret(data, "composio", "key", sealed.trim()).ok()
}

pub(crate) fn write_key(data: &Path, key: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let sealed = seal_secret(data, "composio", "key", key)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(key_file(data))?;
    file.write_all(sealed.as_bytes())?;
    session_url().lock().unwrap().remove(data);
    Ok(())
}

const STUDIO_USER: &str = "legos-studio";
const CATALOG_ID: &str = "composio";

fn unreadable() -> Error {
    Error::engine("Composio sent an answer Studio couldn’t read.")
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
        .map_err(|_| Error::internal())?;
    let mut request = client
        .request(method, format!("{base}{path}"))
        .header("x-api-key", key);
    if let Some(payload) = payload {
        request = request.json(&payload);
    }
    let response = request
        .send()
        .await
        .map_err(|_| Error::engine("Composio didn’t answer. Check your connection."))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    match status {
        s if s.is_success() => serde_json::from_str(&text).map_err(|_| unreadable()),
        StatusCode::UNAUTHORIZED => Err(Error::conflict("Composio rejected the key.")),
        StatusCode::NOT_FOUND => Err(Error::not_found()),
        s => Err(Error::engine(format!("Composio answered {}.", s.as_u16()))),
    }
}

fn entry(slug: &str, name: &str, line: &str, category: &str, logo: Option<&str>) -> Value {
    let mut value = json!({
        "id": format!("composio:{slug}"), "name": name, "line": line, "category": category,
        "sign_in": "oauth", "route": "composio", "server_id": null, "state": "add",
    });
    if let Some(logo) = logo {
        value["logo"] = json!(logo);
    }
    value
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

async fn set_key(data: &Path, base: &str, key: &str) -> Result<Value> {
    let key = key.trim();
    if key.is_empty() || key.len() > 512 {
        return Err(Error::invalid("key must contain 1–512 characters"));
    }
    if let Err(error) = call(base, key, reqwest::Method::GET, "/toolkits?limit=1", None).await {
        return Err(if error.0 == StatusCode::CONFLICT {
            Error::invalid("Composio rejected this key.")
        } else {
            error
        });
    }
    write_key(data, key)?;
    Ok(json!({"has_key": true}))
}

pub(crate) fn clear_key(data: &Path) -> Result<Value> {
    match std::fs::remove_file(key_file(data)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(Error::internal()),
    }
    session_url().lock().unwrap().remove(data);
    Ok(json!({"has_key": false}))
}

async fn list_apps(
    data: &Path,
    base: &str,
    query: &str,
    cursor: &str,
    limit: usize,
) -> Result<Value> {
    let Some(key) = read_key(data) else {
        let needle = query.trim().to_lowercase();
        let items: Vec<Value> = CURATED
            .iter()
            .filter(|(slug, name, ..)| {
                needle.is_empty() || slug.contains(&needle) || name.to_lowercase().contains(&needle)
            })
            .take(limit)
            .map(|(slug, name, line, category)| entry(slug, name, line, category, None))
            .collect();
        return Ok(json!({"has_key": false, "items": items, "next_cursor": null}));
    };
    let mut path = format!("/toolkits?sort_by=usage&limit={limit}");
    for (name, value) in [("search", query.trim()), ("cursor", cursor)] {
        if !value.is_empty() {
            path.push_str(&format!("&{name}={}", urlencode(value)));
        }
    }
    let page = call(base, &key, reqwest::Method::GET, &path, None).await?;
    let items: Vec<Value> = page["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|app| {
            app["slug"]
                .as_str()
                .is_some_and(|slug| slug != "composio" && !has_direct_route(slug))
        })
        .map(|app| {
            let slug = app["slug"].as_str().unwrap_or_default();
            entry(
                slug,
                app["name"].as_str().unwrap_or(slug),
                app["meta"]["description"].as_str().unwrap_or_default(),
                CURATED
                    .iter()
                    .find(|row| row.0 == slug)
                    .map_or("docs", |row| row.3),
                app["meta"]["logo"].as_str(),
            )
        })
        .collect();
    Ok(json!({"has_key": true, "items": items, "next_cursor": page["next_cursor"]}))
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

async fn connect(data: &Path, base: &str, slug: &str) -> Result<Value> {
    let Some(key) = read_key(data) else {
        return Err(Error::conflict("Save a Composio key first."));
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
    Ok(json!({"url": url}))
}

pub(crate) async fn session_upstream(data: &Path) -> Option<(String, Vec<(String, String)>)> {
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

/// The single Studio-wide Composio server record; agents are allowed per agent like any other server.
pub(crate) async fn ensure_server(daemon: &Daemon) -> Result<String> {
    let mut db = store::connection().await?;
    let existing = store::list(&mut db, "mcp_server", None)
        .await?
        .iter()
        .find(|row| row["catalog_id"] == CATALOG_ID)
        .map(|row| field(row, "id").to_string());
    drop(db);
    if let Some(id) = existing {
        return Ok(id);
    }
    let input = json!({
        "name": "Composio", "transport": "http", "endpoint": DEFAULT_BASE,
        "description": "Apps connected through Composio", "catalog_id": CATALOG_ID,
    });
    let view = mcp::save_server(daemon, &input, Some(mcp::catalog_scope(None)), None).await?;
    Ok(field(&view, "id").to_string())
}

/// POST /mcp-servers with `catalog_id: composio:<slug>`: ensure the Studio Composio server and allow the agent.
pub(crate) async fn add(daemon: &Daemon, allow_agent: Option<&str>) -> Result<Value> {
    let id = ensure_server(daemon).await?;
    if let Some(agent) = allow_agent.filter(|agent| !agent.is_empty()) {
        let mut db = store::connection().await?;
        let (mut row, _) = store::get(&mut db, "mcp_server", &id).await?;
        row["scope"]["agents"][agent] = json!("include");
        store::save(&mut db, &row).await?;
        daemon.invalidate_peers();
    }
    mcp::read_server(&id).await
}

/// Composio rows carry the single Studio Composio server; `connected` means a key is saved and the server exists (per-app state needs a network call).
pub(crate) fn decorate(items: &mut [Value], rows: &[Value], data: &Path, agent: Option<&str>) {
    let Some(server) = rows.iter().find(|row| row["catalog_id"] == CATALOG_ID) else {
        return;
    };
    let connected = read_key(data).is_some();
    for item in items.iter_mut().filter(|item| item["route"] == "composio") {
        item["server_id"] = server["id"].clone();
        item["state"] = json!(if connected { "connected" } else { "add" });
        if let Some(agent) = agent {
            item["allowed"] = json!(server["scope"]["agents"][agent] == "include");
        }
    }
}

async fn set_key_route(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let payload = body(&req)?;
    let key = payload["key"].as_str().unwrap_or_default();
    let saved = set_key(&daemon.config.data, base(), key).await?;
    ensure_server(&daemon).await?;
    Ok(json_response(StatusCode::OK, saved))
}

async fn delete_key_route(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    Ok(json_response(
        StatusCode::OK,
        clear_key(&daemon.config.data)?,
    ))
}

async fn apps_route(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let limit = http::query(&req, "limit")
        .and_then(|value| value.parse().ok())
        .map_or(30, |value: usize| value.clamp(1, 100));
    let result = list_apps(
        &daemon.config.data,
        base(),
        &http::query(&req, "query").unwrap_or_default(),
        &http::query(&req, "cursor").unwrap_or_default(),
        limit,
    )
    .await?;
    Ok(json_response(StatusCode::OK, result))
}

async fn connect_route(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let slug = slug.strip_prefix("composio:").unwrap_or(&slug);
    let linked = connect(&daemon.config.data, base(), slug).await?;
    ensure_server(&daemon).await?;
    Ok(json_response(StatusCode::OK, linked))
}

#[cfg(test)]
mod tests {
    use super::*;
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

        let before = list_apps(data, &base, "", "", 30).await.unwrap();
        assert_eq!(before["has_key"], false);
        assert_eq!(before["items"].as_array().unwrap().len(), CURATED.len());
        let hit = list_apps(data, &base, "HUB", "", 30).await.unwrap();
        assert_eq!(hit["items"][0]["id"], "composio:hubspot");
        assert_eq!(
            connect(data, &base, "notion").await.unwrap_err().0,
            StatusCode::CONFLICT
        );

        let rejected = set_key(data, &base, "bad-key").await.unwrap_err();
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);
        assert!(!key_file(data).exists());
        assert!(set_key(data, &base, "  ").await.is_err());

        assert_eq!(
            set_key(data, &base, "good-key").await.unwrap(),
            json!({"has_key": true})
        );
        assert!(
            !std::fs::read_to_string(key_file(data))
                .unwrap()
                .contains("good-key")
        );

        let after = list_apps(data, &base, "", "", 30).await.unwrap();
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
        assert_eq!(linked, json!({"url": "https://connect.test/s1/github"}));

        let (_, url) = create_session(&base, "good-key").await.unwrap();
        assert_eq!(url, "http://mcp.test/legos-studio");

        assert_eq!(clear_key(data).unwrap(), json!({"has_key": false}));
        assert!(read_key(data).is_none());
        assert_eq!(
            list_apps(data, &base, "", "", 30).await.unwrap()["has_key"],
            false
        );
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
        assert_eq!(error.0, StatusCode::CONFLICT);
        assert!(!error.2.contains("revoked"));
    }
}
