//! Sign-in lives in the new crates; this wires it to old code.

use std::path::{Path, PathBuf};

use application::connections::SignIns;
use application::connections::ports::SignInAdapters;
use infrastructure::connections::oauth::OAuth;
#[cfg(test)]
use infrastructure::connections::record::Record;
use infrastructure::db::SqliteDatabase;
#[cfg(test)]
use serde_json::Value;

use crate::{http::Result, hub::ActivityLog};

pub struct Legacy;

impl SignInAdapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Server = OAuth;
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn cases_of(data: PathBuf, port: u16) -> SignIns<Legacy> {
    SignIns {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        server: OAuth(data),
        redirect: format!("http://127.0.0.1:{port}/oauth/callback"),
        clock: now,
    }
}

#[cfg(test)]
pub(crate) fn sign_in_state(server: &Value) -> &'static str {
    Record::server(server).sign_in_state(now())
}

#[cfg(test)]
pub(crate) async fn bearer(data: &Path, server_id: &str) -> Option<String> {
    cases_of(data.into(), 0).renewed_bearer(server_id).await
}

pub(crate) async fn sign_out(data: &Path, id: &str) -> Result<()> {
    cases_of(data.into(), 0).sign_out(id).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::{get, post};

    use super::*;
    use crate::store;
    use base64::Engine as _;
    use laravel::db::sqlx::Connection;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use url::Url;

    fn digest(value: &str) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes()))
    }

    async fn start_sign_in(data: &Path, id: &str, redirect: &str) -> Result<Value> {
        let started = cases_of(data.into(), 0).start(id, redirect).await?;
        Ok(json!({"authorization_url": started.authorization_url}))
    }

    async fn complete(data: &Path, id: &str, state: &str, code: &str) -> Result<(Value, i64, i64)> {
        let (view, head, version) = cases_of(data.into(), 0).complete(id, state, code).await?;
        Ok((json!(view), head, version))
    }

    async fn sign_out(data: &Path, id: &str) -> Result<(Value, i64, i64)> {
        let (view, head, version) = cases_of(data.into(), 0).sign_out(id).await?;
        Ok((json!(view), head, version))
    }

    async fn load(id: &str) -> Option<Value> {
        let mut db = store::connection().await.ok()?;
        store::get(&mut db, "mcp_server", id)
            .await
            .ok()
            .map(|(s, _)| s)
    }

    async fn mutate(id: &str, change: impl FnOnce(&mut Value)) {
        let mut db = store::connection().await.unwrap();
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let (mut server, _) = store::get(&mut tx, "mcp_server", id).await.unwrap();
        change(&mut server);
        store::save(&mut tx, &server).await.unwrap();
        tx.commit().await.unwrap();
    }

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
            mutate("mcs_t", |s| s["oauth"]["pending"]["expires"] = json!(1)).await;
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
