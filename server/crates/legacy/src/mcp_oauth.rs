use std::path::Path;
use std::time::Duration;

use axum::http::StatusCode;
use base64::Engine as _;
use laravel::db::sqlx::Connection;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{
    Daemon,
    http::{self, Error, Result, body, json_response, snapshot},
    hub, mcp,
    store::{self, field},
};

const PENDING_SECONDS: i64 = 600;
const REFRESH_SKEW: i64 = 60;

pub fn routes(route: &mut Router) {
    route.post("/mcp-servers/{id}/sign-in", start);
    route.delete("/mcp-servers/{id}/sign-in", sign_out_handler);
    route.post("/mcp-servers/{id}/sign-in/finish", finish);
}

pub(crate) fn sign_in_state(server: &Value) -> &'static str {
    if !matches!(server["transport"].as_str(), Some("http" | "sse")) {
        return "unsupported";
    }
    let oauth = &server["oauth"];
    if oauth["tokens"].is_string() {
        "signed_in"
    } else if oauth["pending"]["expires"].as_i64().unwrap_or(0) > now() {
        "waiting"
    } else if oauth["reauth"] == true {
        "sign_in_again"
    } else {
        match oauth["error"].as_str() {
            Some("unreachable") => "unreachable",
            Some("unsupported") => "unsupported",
            _ => "needs_sign_in",
        }
    }
}

pub(crate) async fn bearer(data: &Path, server_id: &str) -> Option<String> {
    static REFRESH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let access = |tokens: &Value| tokens["access_token"].as_str().map(str::to_owned);
    let fresh = |tokens: &Value| tokens["expires_at"].as_i64().unwrap_or(0) > now() + REFRESH_SKEW;
    let (_, tokens) = load_tokens(data, server_id).await?;
    if fresh(&tokens) {
        return access(&tokens);
    }
    let _guard = REFRESH.lock().await;
    let (server, tokens) = load_tokens(data, server_id).await?;
    if fresh(&tokens) {
        return access(&tokens);
    }
    let Some(refresh_token) = tokens["refresh_token"].as_str() else {
        lose_login(server_id).await;
        return None;
    };
    let client = open_json(data, "oauth_client", server_id, &server["oauth"]["client"])?;
    let endpoint = server["oauth"]["meta"]["token_endpoint"].as_str()?;
    let mut form = client_form(&client);
    form.push(("grant_type", "refresh_token".into()));
    form.push(("refresh_token", refresh_token.into()));
    if let Some(resource) = server["oauth"]["meta"]["resource"].as_str() {
        form.push(("resource", resource.into()));
    }
    match token_call(&http_client().ok()?, endpoint, &form).await {
        Ok(reply) => {
            let renewed = tokens_from(&reply, Some(refresh_token));
            let sealed = seal_json(data, "oauth_tokens", server_id, &renewed).ok()?;
            mutate(server_id, |s| {
                oauth(s)["tokens"] = json!(sealed);
                Ok(())
            })
            .await
            .ok()?;
            access(&renewed)
        }
        Err(code)
            if matches!(
                code.as_str(),
                "invalid_grant" | "invalid_client" | "unauthorized_client"
            ) =>
        {
            lose_login(server_id).await;
            None
        }
        Err(_) => tokens["expires_at"]
            .as_i64()
            .filter(|at| *at > now())
            .and_then(|_| access(&tokens)),
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn random(bytes: usize) -> Result<String> {
    let mut buf = vec![0_u8; bytes];
    getrandom::fill(&mut buf).map_err(|_| Error::internal())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
}

fn digest(value: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes()))
}

fn oauth(server: &mut Value) -> &mut Value {
    if !server["oauth"].is_object() {
        server["oauth"] = json!({});
    }
    &mut server["oauth"]
}

fn seal_json(data: &Path, purpose: &str, id: &str, value: &Value) -> Result<String> {
    mcp::seal_secret(data, purpose, id, &value.to_string())
}

fn open_json(data: &Path, purpose: &str, id: &str, sealed: &Value) -> Option<Value> {
    let plain = mcp::open_secret(data, purpose, id, sealed.as_str()?).ok()?;
    serde_json::from_str(&plain).ok()
}

async fn load(id: &str) -> Option<Value> {
    let mut db = store::connection().await.ok()?;
    store::get(&mut db, "mcp_server", id)
        .await
        .ok()
        .map(|(s, _)| s)
}

async fn load_tokens(data: &Path, id: &str) -> Option<(Value, Value)> {
    let server = load(id).await?;
    let tokens = open_json(data, "oauth_tokens", id, &server["oauth"]["tokens"])?;
    Some((server, tokens))
}

async fn mutate(id: &str, change: impl FnOnce(&mut Value) -> Result<()>) -> Result<(Value, i64)> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut server, version) = store::get(&mut tx, "mcp_server", id).await?;
    change(&mut server)?;
    store::save(&mut tx, &server).await?;
    tx.commit().await?;
    Ok((server, version + 1))
}

async fn lose_login(id: &str) {
    let _ = mutate(id, |s| {
        if let Some(o) = oauth(s).as_object_mut() {
            o.remove("tokens");
        }
        oauth(s)["reauth"] = json!(true);
        Ok(())
    })
    .await;
}

async fn publish(id: &str, raw: &Value) -> Result<(Value, i64)> {
    let mut view = mcp::read_server(id).await?;
    view["sign_in"] = json!(sign_in_state(raw));
    if let Some(obj) = view.as_object_mut() {
        obj.remove("oauth");
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    hub::emit(&mut tx, "node", "mcp_server.updated", &view).await?;
    let seq = store::head(&mut tx).await?;
    tx.commit().await?;
    Ok((view, seq))
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| Error::internal())
}

// shortcut: no private-address check on discovered endpoints, add one before exposing the daemon beyond the owner's devices
fn secure(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    (url.scheme() == "https" || (url.scheme() == "http" && loopback)).then_some(url)
}

enum Fail {
    Unreachable(String),
    Unsupported(String),
}

struct Meta {
    json: Value,
    registration_endpoint: Option<String>,
}

fn well_known(url: &Url, name: &str) -> String {
    let path = url.path().trim_end_matches('/');
    format!(
        "{}/.well-known/{name}{path}",
        url.origin().ascii_serialization()
    )
}

fn header_param(header: &str, name: &str) -> Option<String> {
    let rest = &header[header.find(&format!("{name}="))? + name.len() + 1..];
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().map(str::to_owned),
        None => rest.split([',', ' ']).next().map(str::to_owned),
    }
}

async fn fetch_json(http: &reqwest::Client, url: &str) -> std::result::Result<Option<Value>, Fail> {
    let unreachable = || Fail::Unreachable("Could not reach the sign-in server".into());
    let reply = http
        .get(url)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| unreachable())?;
    if !reply.status().is_success() {
        return Ok(None);
    }
    let bytes = reply.bytes().await.map_err(|_| unreachable())?;
    Ok((bytes.len() <= 1 << 20)
        .then(|| serde_json::from_slice(&bytes).ok())
        .flatten())
}

async fn discover(http: &reqwest::Client, endpoint: &str) -> std::result::Result<Meta, Fail> {
    let unsupported = |why: &str| Fail::Unsupported(why.to_owned());
    let endpoint =
        secure(endpoint).ok_or_else(|| unsupported("The server address must be https"))?;
    let probe = http
        .post(endpoint.as_str())
        .header("accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"legos-studio","version":"0"}}}))
        .send()
        .await
        .map_err(|_| Fail::Unreachable("Could not reach the server".into()))?;
    let challenge = probe
        .headers()
        .get_all("www-authenticate")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| header_param(v, "resource_metadata"));
    let prm_url = challenge.unwrap_or_else(|| well_known(&endpoint, "oauth-protected-resource"));
    secure(&prm_url).ok_or_else(|| unsupported("Unsafe resource metadata address"))?;
    let prm = fetch_json(http, &prm_url)
        .await?
        .ok_or_else(|| unsupported("The server does not offer sign-in"))?;
    let resource = match prm["resource"].as_str() {
        Some(resource) => {
            if !Url::parse(resource).is_ok_and(|r| r.origin() == endpoint.origin()) {
                return Err(unsupported("Resource metadata does not match the server"));
            }
            resource.to_owned()
        }
        None => {
            let mut bare = endpoint.clone();
            bare.set_query(None);
            bare.set_fragment(None);
            bare.to_string()
        }
    };
    let issuer = prm["authorization_servers"][0]
        .as_str()
        .ok_or_else(|| unsupported("No authorization server listed"))?;
    let issuer_url =
        secure(issuer).ok_or_else(|| unsupported("Unsafe authorization server address"))?;
    let path = issuer_url.path().trim_end_matches('/');
    let origin = issuer_url.origin().ascii_serialization();
    let candidates = [
        format!("{origin}/.well-known/oauth-authorization-server{path}"),
        format!("{origin}/.well-known/openid-configuration{path}"),
        format!("{origin}{path}/.well-known/openid-configuration"),
    ];
    let mut found = None;
    for candidate in candidates {
        if let Some(md) = fetch_json(http, &candidate).await? {
            found = Some(md);
            break;
        }
    }
    let md = found.ok_or_else(|| unsupported("No authorization server metadata"))?;
    if md["issuer"].as_str().map(|i| i.trim_end_matches('/')) != Some(issuer.trim_end_matches('/'))
    {
        return Err(unsupported("Authorization server issuer does not match"));
    }
    let endpoint_of = |key: &str| {
        md[key]
            .as_str()
            .filter(|u| secure(u).is_some())
            .map(str::to_owned)
    };
    let (Some(authorization), Some(token)) = (
        endpoint_of("authorization_endpoint"),
        endpoint_of("token_endpoint"),
    ) else {
        return Err(unsupported("Authorization server endpoints are missing"));
    };
    let s256 = md["code_challenge_methods_supported"]
        .as_array()
        .is_some_and(|m| m.iter().any(|v| v == "S256"));
    if !s256 {
        return Err(unsupported("The server does not support PKCE S256"));
    }
    Ok(Meta {
        registration_endpoint: endpoint_of("registration_endpoint"),
        json: json!({
            "issuer": issuer,
            "authorization_endpoint": authorization,
            "token_endpoint": token,
            "revocation_endpoint": endpoint_of("revocation_endpoint"),
            "resource": resource,
        }),
    })
}

async fn register(
    http: &reqwest::Client,
    meta: &Meta,
    redirect: &str,
) -> std::result::Result<Value, Fail> {
    let unsupported = |why: &str| Fail::Unsupported(why.to_owned());
    let url = meta
        .registration_endpoint
        .as_deref()
        .ok_or_else(|| unsupported("This server needs a pre-registered client"))?;
    let reply = http
        .post(url)
        .json(&json!({
            "client_name": "Legos Studio",
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }))
        .send()
        .await
        .map_err(|_| Fail::Unreachable("Could not reach the sign-in server".into()))?;
    if !reply.status().is_success() {
        return Err(unsupported("Client registration was refused"));
    }
    let registered: Value = reply
        .json()
        .await
        .map_err(|_| unsupported("Invalid registration reply"))?;
    let client_id = registered["client_id"]
        .as_str()
        .ok_or_else(|| unsupported("Invalid registration reply"))?;
    Ok(
        json!({"client_id": client_id, "client_secret": registered["client_secret"], "redirect_uri": redirect}),
    )
}

fn client_form(client: &Value) -> Vec<(&'static str, String)> {
    let mut form = vec![("client_id", field(client, "client_id").to_owned())];
    if let Some(secret) = client["client_secret"].as_str() {
        form.push(("client_secret", secret.to_owned()));
    }
    form
}

async fn token_call(
    http: &reqwest::Client,
    endpoint: &str,
    form: &[(&str, String)],
) -> std::result::Result<Value, String> {
    let encoded = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form.iter().map(|(k, v)| (*k, v.as_str())))
        .finish();
    let reply = http
        .post(endpoint)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(encoded)
        .send()
        .await
        .map_err(|_| "network".to_owned())?;
    let ok = reply.status().is_success();
    let value: Value = reply.json().await.map_err(|_| "server_error".to_owned())?;
    if !ok || !value["access_token"].is_string() {
        return Err(value["error"].as_str().unwrap_or("server_error").to_owned());
    }
    if value["token_type"]
        .as_str()
        .is_some_and(|t| !t.eq_ignore_ascii_case("bearer"))
    {
        return Err("unsupported_token_type".into());
    }
    Ok(value)
}

fn tokens_from(reply: &Value, previous_refresh: Option<&str>) -> Value {
    json!({
        "access_token": reply["access_token"],
        "refresh_token": reply["refresh_token"].as_str().or(previous_refresh),
        "expires_at": now() + reply["expires_in"].as_i64().unwrap_or(3600),
    })
}

fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/oauth/callback")
}

pub(crate) async fn start_sign_in(data: &Path, id: &str, redirect: &str) -> Result<Value> {
    let (server, _) = {
        let mut db = store::connection().await?;
        store::get(&mut db, "mcp_server", id).await?
    };
    if !matches!(server["transport"].as_str(), Some("http" | "sse")) {
        return Err(Error::conflict("Sign-in applies to HTTP and SSE servers"));
    }
    let http = http_client()?;
    let found = async {
        let meta = discover(&http, field(&server, "endpoint")).await?;
        let reusable =
            open_json(data, "oauth_client", id, &server["oauth"]["client"]).filter(|c| {
                c["redirect_uri"] == redirect
                    && server["oauth"]["meta"]["issuer"] == meta.json["issuer"]
            });
        let client = match reusable {
            Some(client) => client,
            None => register(&http, &meta, redirect).await?,
        };
        Ok::<_, Fail>((meta, client))
    }
    .await;
    let (meta, client) = match found {
        Ok(found) => found,
        Err(fail) => {
            let (kind, message) = match fail {
                Fail::Unreachable(m) => ("unreachable", m),
                Fail::Unsupported(m) => ("unsupported", m),
            };
            mutate(id, |s| {
                oauth(s)["error"] = json!(kind);
                Ok(())
            })
            .await?;
            return Err(Error::conflict(message));
        }
    };
    let verifier = random(48)?;
    let state = format!("{id}.{}", random(24)?);
    let mut url =
        Url::parse(field(&meta.json, "authorization_endpoint")).map_err(|_| Error::internal())?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", field(&client, "client_id"))
        .append_pair("redirect_uri", redirect)
        .append_pair("state", &state)
        .append_pair("code_challenge", &digest(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", field(&meta.json, "resource"));
    let sealed_client = seal_json(data, "oauth_client", id, &client)?;
    let pending = json!({
        "state_hash": digest(&state),
        "verifier": mcp::seal_secret(data, "oauth_verifier", id, &verifier)?,
        "redirect_uri": redirect,
        "expires": now() + PENDING_SECONDS,
    });
    mutate(id, |s| {
        let o = oauth(s);
        o["meta"] = meta.json;
        o["client"] = json!(sealed_client);
        o["pending"] = pending;
        if let Some(map) = o.as_object_mut() {
            map.remove("error");
        }
        Ok(())
    })
    .await?;
    Ok(json!({"authorization_url": url.to_string(), "expires_at": store::time(PENDING_SECONDS)}))
}

async fn take_pending(id: &str, state: &str) -> Result<Value> {
    let mut taken = None;
    let mut expired = false;
    mutate(id, |s| {
        let pending = s["oauth"]["pending"].clone();
        if !pending.is_object() {
            return Err(Error::conflict("No sign-in is pending"));
        }
        let expected = pending["state_hash"].as_str().unwrap_or_default();
        // comparing digests of the random state leaks nothing useful about the state itself
        if digest(state) != expected {
            return Err(Error::invalid("Unknown sign-in state"));
        }
        if let Some(o) = oauth(s).as_object_mut() {
            o.remove("pending");
        }
        if pending["expires"].as_i64().unwrap_or(0) <= now() {
            expired = true;
        } else {
            taken = Some(pending);
        }
        Ok(())
    })
    .await?;
    if expired {
        return Err(Error::invalid("The sign-in expired; start it again"));
    }
    taken.ok_or_else(Error::internal)
}

pub(crate) async fn complete(
    data: &Path,
    id: &str,
    state: &str,
    code: &str,
) -> Result<(Value, i64, i64)> {
    let pending = take_pending(id, state).await?;
    let server = load(id).await.ok_or_else(Error::not_found)?;
    let client = open_json(data, "oauth_client", id, &server["oauth"]["client"])
        .ok_or_else(Error::internal)?;
    let verifier = mcp::open_secret(data, "oauth_verifier", id, field(&pending, "verifier"))?;
    let meta = &server["oauth"]["meta"];
    let mut form = client_form(&client);
    form.extend([
        ("grant_type", "authorization_code".to_owned()),
        ("code", code.to_owned()),
        ("redirect_uri", field(&pending, "redirect_uri").to_owned()),
        ("code_verifier", verifier),
        ("resource", field(meta, "resource").to_owned()),
    ]);
    let reply = token_call(&http_client()?, field(meta, "token_endpoint"), &form)
        .await
        .map_err(|code| Error::invalid(format!("The server refused the sign-in ({code})")))?;
    let sealed = seal_json(data, "oauth_tokens", id, &tokens_from(&reply, None))?;
    let (raw, version) = mutate(id, |s| {
        let o = oauth(s);
        o["tokens"] = json!(sealed);
        if let Some(map) = o.as_object_mut() {
            map.remove("reauth");
            map.remove("error");
        }
        Ok(())
    })
    .await?;
    let (view, seq) = publish(id, &raw).await?;
    Ok((view, seq, version))
}

pub(crate) async fn sign_out(data: &Path, id: &str) -> Result<(Value, i64, i64)> {
    let server = load(id).await.ok_or_else(Error::not_found)?;
    let meta = &server["oauth"]["meta"];
    let tokens = open_json(data, "oauth_tokens", id, &server["oauth"]["tokens"]);
    let client = open_json(data, "oauth_client", id, &server["oauth"]["client"]);
    if let (Some(tokens), Some(client), Some(endpoint)) =
        (tokens, client, meta["revocation_endpoint"].as_str())
    {
        let (token, hint) = match tokens["refresh_token"].as_str() {
            Some(refresh) => (refresh, "refresh_token"),
            None => (field(&tokens, "access_token"), "access_token"),
        };
        let mut form = client_form(&client);
        form.push(("token", token.to_owned()));
        form.push(("token_type_hint", hint.into()));
        // best effort per RFC 7009: local sign-out proceeds even if the server cannot be reached
        let _ = token_call(&http_client()?, endpoint, &form).await;
    }
    let (raw, version) = mutate(id, |s| {
        if let Some(o) = oauth(s).as_object_mut() {
            for key in ["tokens", "pending", "reauth"] {
                o.remove(key);
            }
        }
        Ok(())
    })
    .await?;
    let (view, seq) = publish(id, &raw).await?;
    Ok((view, seq, version))
}

fn state_server(state: &str) -> Option<&str> {
    state.rsplit_once('.').map(|(id, _)| id)
}

async fn start(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    _req: Request,
) -> Result<Response> {
    let started =
        start_sign_in(&daemon.config.data, &id, &redirect_uri(daemon.config.port)).await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, started))
}

async fn finish(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    let url = Url::parse(http::required(&input, "callback_url", 4096)?)
        .map_err(|_| Error::invalid("callback_url is not a valid URL"))?;
    let param = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let state = param("state").ok_or_else(|| Error::invalid("The pasted URL has no state"))?;
    if state_server(&state) != Some(id.as_str()) {
        return Err(Error::invalid("Unknown sign-in state"));
    }
    if param("error").is_some() {
        let _ = take_pending(&id, &state).await;
        return Err(Error::invalid("The sign-in was declined"));
    }
    let code = param("code").ok_or_else(|| Error::invalid("The pasted URL has no code"))?;
    let (view, seq, version) = complete(&daemon.config.data, &id, &state, &code).await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(snapshot(view, seq, Some(version)))
}

async fn sign_out_handler(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    _req: Request,
) -> Result<Response> {
    let (view, seq, version) = sign_out(&daemon.config.data, &id).await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(snapshot(view, seq, Some(version)))
}

fn page(status: StatusCode, message: &str) -> Response {
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>Legos Studio</title><body style=\"font:16px system-ui;margin:4rem auto;max-width:28rem\"><h1>Legos Studio</h1><p>{message}</p>"
    );
    let mut res = (status, html).into_response();
    for (name, value) in [
        ("content-type", "text/html; charset=utf-8"),
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
    ] {
        http::put_header(&mut res, name, value.into());
    }
    res
}

pub(crate) async fn callback(daemon: Inject<Daemon>, req: Request) -> Response {
    let invalid = || page(StatusCode::BAD_REQUEST, "This sign-in link is not valid.");
    let Some(state) = http::query(&req, "state") else {
        return invalid();
    };
    let Some(id) = state_server(&state).map(str::to_owned) else {
        return invalid();
    };
    if http::query(&req, "error").is_some() {
        let _ = take_pending(&id, &state).await;
        return page(
            StatusCode::BAD_REQUEST,
            "The sign-in was declined. You can close this tab.",
        );
    }
    let Some(code) = http::query(&req, "code") else {
        return invalid();
    };
    match complete(&daemon.config.data, &id, &state, &code).await {
        Ok(_) => {
            daemon.invalidate_peers();
            hub::notify(&daemon);
            page(
                StatusCode::OK,
                "Signed in. You can close this tab and return to Studio.",
            )
        }
        Err(_) => page(
            StatusCode::BAD_REQUEST,
            "The sign-in could not be completed. Start it again from Studio.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};

    use super::*;

    #[derive(Default)]
    struct Fake {
        challenge: String,
        expires_in: i64,
        bad_issuer: bool,
        fail_refresh: bool,
        broken: bool,
        registrations: u32,
        grants: Vec<String>,
        revoked: Vec<String>,
        resources: Vec<String>,
    }

    type Shared = Arc<Mutex<Fake>>;

    fn form(body: &str) -> Vec<(String, String)> {
        url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect()
    }

    fn pick(pairs: &[(String, String)], key: &str) -> String {
        pairs
            .iter()
            .find(|(n, _)| n == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    async fn serve() -> (String, Shared) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let fake: Shared = Arc::new(Mutex::new(Fake {
            expires_in: 3600,
            ..Default::default()
        }));
        let challenge =
            format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\"");
        let resource = json!({"resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/as")]});
        let b = base.clone();
        let app = axum::Router::new()
            .route(
                "/mcp",
                post(move || async move {
                    let mut h = HeaderMap::new();
                    h.insert("www-authenticate", challenge.parse().unwrap());
                    (StatusCode::UNAUTHORIZED, h)
                }),
            )
            .route(
                "/.well-known/oauth-protected-resource/mcp",
                get(move || async move { axum::Json(resource) }),
            )
            .route(
                "/.well-known/oauth-authorization-server/as",
                get(move |State(f): State<Shared>| async move {
                    let issuer = if f.lock().unwrap().bad_issuer {
                        "https://evil.example/as".to_owned()
                    } else {
                        format!("{b}/as")
                    };
                    axum::Json(json!({"issuer": issuer, "authorization_endpoint": format!("{b}/authorize"),
                        "token_endpoint": format!("{b}/token"), "registration_endpoint": format!("{b}/register"),
                        "revocation_endpoint": format!("{b}/revoke"), "code_challenge_methods_supported": ["S256"]}))
                }),
            )
            .route(
                "/register",
                post(|State(f): State<Shared>| async move {
                    f.lock().unwrap().registrations += 1;
                    (StatusCode::CREATED, axum::Json(json!({"client_id": "cid"})))
                }),
            )
            .route(
                "/token",
                post(|State(f): State<Shared>, body: String| async move {
                    let mut f = f.lock().unwrap();
                    let p = form(&body);
                    f.grants.push(pick(&p, "grant_type"));
                    f.resources.push(pick(&p, "resource"));
                    let bad = |e: &str| (StatusCode::BAD_REQUEST, axum::Json(json!({"error": e})));
                    match pick(&p, "grant_type").as_str() {
                        "authorization_code" => {
                            if pick(&p, "code") != "code1"
                                || digest(&pick(&p, "code_verifier")) != f.challenge
                            {
                                return bad("invalid_grant");
                            }
                            (
                                StatusCode::OK,
                                axum::Json(json!({"access_token": "AT1", "refresh_token": "RT1", "token_type": "Bearer", "expires_in": f.expires_in})),
                            )
                        }
                        "refresh_token" if f.broken => bad("server_error"),
                        "refresh_token" if f.fail_refresh => bad("invalid_grant"),
                        "refresh_token" if pick(&p, "refresh_token") == "RT1" => (
                            StatusCode::OK,
                            axum::Json(json!({"access_token": "AT2", "refresh_token": "RT2", "token_type": "bearer", "expires_in": 3600})),
                        ),
                        _ => bad("invalid_grant"),
                    }
                }),
            )
            .route(
                "/revoke",
                post(|State(f): State<Shared>, body: String| async move {
                    f.lock().unwrap().revoked.push(pick(&form(&body), "token"));
                    StatusCode::OK
                }),
            )
            .with_state(fake.clone());
        #[allow(clippy::disallowed_methods)] // plain tokio test server, no app context
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (base, fake)
    }

    fn data_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("secret.key"), [7_u8; 32]).unwrap();
        dir
    }

    async fn add_server(base: &str) {
        let mut db = store::connection().await.unwrap();
        let server = json!({"id": "mcs_t", "name": "t", "transport": "http", "endpoint": format!("{base}/mcp"),
            "enabled": true, "confirmed": true, "tools": [], "last_error": false});
        store::add(&mut db, "mcp_server", "", &server)
            .await
            .unwrap();
    }

    const REDIRECT: &str = "http://127.0.0.1:1/oauth/callback";

    async fn begin(data: &Path, fake: &Shared) -> (String, Value) {
        let started = start_sign_in(data, "mcs_t", REDIRECT).await.unwrap();
        let url = Url::parse(started["authorization_url"].as_str().unwrap()).unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["client_id"], "cid");
        assert_eq!(q["redirect_uri"], REDIRECT);
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(q["resource"].ends_with("/mcp"));
        fake.lock().unwrap().challenge = q["code_challenge"].clone();
        (q["state"].clone(), load("mcs_t").await.unwrap())
    }

    async fn all_events() -> String {
        let mut db = store::connection().await.unwrap();
        let rows: Vec<String> = laravel::db::sqlx::query_scalar("SELECT data FROM events")
            .fetch_all(&mut *db)
            .await
            .unwrap();
        rows.join("\n")
    }

    #[tokio::test]
    async fn sign_in_discovers_registers_and_checks_pkce_state_and_secrecy() {
        store::in_app(async || {
            let (base, fake) = serve().await;
            let dir = data_dir();
            let data = dir.path();
            add_server(&base).await;
            let (state, raw) = begin(data, &fake).await;
            assert_eq!(sign_in_state(&raw), "waiting");
            assert!(
                complete(data, "mcs_t", "mcs_t.wrong", "code1")
                    .await
                    .is_err()
            );
            assert_eq!(sign_in_state(&load("mcs_t").await.unwrap()), "waiting");
            let (view, _, _) = complete(data, "mcs_t", &state, "code1").await.unwrap();
            assert_eq!(view["sign_in"], "signed_in");
            let leaked = format!("{view}{}", all_events().await);
            assert!(
                !leaked.contains("AT1") && !leaked.contains("RT1") && !leaked.contains("\"oauth\"")
            );
            assert!(complete(data, "mcs_t", &state, "code1").await.is_err());
            assert_eq!(bearer(data, "mcs_t").await.as_deref(), Some("AT1"));
            let f = fake.lock().unwrap();
            assert_eq!(f.registrations, 1);
            assert!(f.resources[0].ends_with("/mcp"));
        })
        .await;
    }

    #[tokio::test]
    async fn expired_state_is_rejected_and_consumed() {
        store::in_app(async || {
            let (base, fake) = serve().await;
            let dir = data_dir();
            add_server(&base).await;
            let (state, _) = begin(dir.path(), &fake).await;
            mutate("mcs_t", |s| {
                oauth(s)["pending"]["expires"] = json!(1);
                Ok(())
            })
            .await
            .unwrap();
            assert!(
                complete(dir.path(), "mcs_t", &state, "code1")
                    .await
                    .is_err()
            );
            assert!(load("mcs_t").await.unwrap()["oauth"]["pending"].is_null());
        })
        .await;
    }

    #[tokio::test]
    async fn refresh_revoke_and_lost_login() {
        store::in_app(async || {
            let (base, fake) = serve().await;
            let dir = data_dir();
            let data = dir.path();
            add_server(&base).await;
            fake.lock().unwrap().expires_in = 5;
            let (state, _) = begin(data, &fake).await;
            complete(data, "mcs_t", &state, "code1").await.unwrap();
            assert_eq!(bearer(data, "mcs_t").await.as_deref(), Some("AT2"));
            assert_eq!(bearer(data, "mcs_t").await.as_deref(), Some("AT2"));
            assert_eq!(
                fake.lock().unwrap().grants,
                ["authorization_code", "refresh_token"]
            );
            let (view, _, _) = sign_out(data, "mcs_t").await.unwrap();
            assert_eq!(view["sign_in"], "needs_sign_in");
            assert_eq!(fake.lock().unwrap().revoked, ["RT2"]);
            assert!(bearer(data, "mcs_t").await.is_none());

            let (state, _) = begin(data, &fake).await;
            complete(data, "mcs_t", &state, "code1").await.unwrap();
            fake.lock().unwrap().fail_refresh = true;
            assert!(bearer(data, "mcs_t").await.is_none());
            assert_eq!(
                sign_in_state(&load("mcs_t").await.unwrap()),
                "sign_in_again"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn a_token_that_cannot_be_renewed_now_is_used_until_it_expires() {
        store::in_app(async || {
            let (base, fake) = serve().await;
            let dir = data_dir();
            let data = dir.path();
            add_server(&base).await;
            for (expires_in, wanted) in [(30, Some("AT1")), (-1, None)] {
                fake.lock().unwrap().expires_in = expires_in;
                fake.lock().unwrap().broken = false;
                let (state, _) = begin(data, &fake).await;
                complete(data, "mcs_t", &state, "code1").await.unwrap();
                fake.lock().unwrap().broken = true;
                assert_eq!(bearer(data, "mcs_t").await.as_deref(), wanted);
                assert_eq!(sign_in_state(&load("mcs_t").await.unwrap()), "signed_in");
            }
            fake.lock().unwrap().broken = false;
            assert_eq!(bearer(data, "mcs_t").await.as_deref(), Some("AT2"));
            assert_eq!(fake.lock().unwrap().registrations, 1, "the client is kept");
        })
        .await;
    }

    #[tokio::test]
    async fn two_requests_renew_a_token_once() {
        store::in_app(async || {
            let (base, fake) = serve().await;
            let dir = data_dir();
            let data = dir.path();
            add_server(&base).await;
            fake.lock().unwrap().expires_in = 5;
            let (state, _) = begin(data, &fake).await;
            complete(data, "mcs_t", &state, "code1").await.unwrap();
            let both = tokio::join!(bearer(data, "mcs_t"), bearer(data, "mcs_t"));
            assert_eq!(both, (Some("AT2".into()), Some("AT2".into())));
            assert_eq!(
                fake.lock().unwrap().grants,
                ["authorization_code", "refresh_token"]
            );
        })
        .await;
    }

    #[tokio::test]
    async fn issuer_mismatch_is_refused() {
        store::in_app(async || {
            let (base, fake) = serve().await;
            let dir = data_dir();
            add_server(&base).await;
            fake.lock().unwrap().bad_issuer = true;
            assert!(start_sign_in(dir.path(), "mcs_t", REDIRECT).await.is_err());
            assert_eq!(sign_in_state(&load("mcs_t").await.unwrap()), "unsupported");
        })
        .await;
    }
}
