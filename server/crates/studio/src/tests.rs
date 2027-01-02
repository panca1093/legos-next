use application::spaces::ports::Shells;
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use axum::http::Method;
use chrono::{TimeZone, Utc};
use laravel::db::sqlx;
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell, watch};

use crate::{Daemon, acp, api, harness, mcp, node, routines, skills, store, vecmem};

struct Env {
    base: String,
    token: String,
    data: PathBuf,
    daemon: Arc<Daemon>,
    app: Application,
    client: reqwest::Client,
}

static SERVER: OnceCell<Mutex<Env>> = OnceCell::const_new();

fn fakeengine_path() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join("fakeengine");
    assert!(
        path.is_file(),
        "fakeengine binary missing at {}; run server/scripts/build-fakeengine.sh first",
        path.display()
    );
    path
}

async fn server() -> tokio::sync::MutexGuard<'static, Env> {
    let lock = SERVER
        .get_or_init(|| async {
            let dir = tempfile::Builder::new()
                .prefix("legos-rs-test-")
                .tempdir()
                .expect("tempdir")
                .keep();
            let fake = fakeengine_path();
            let wrapper_path = dir.join("fake-acp-wrap.py");
            fs::write(
                &wrapper_path,
                format!(
                    r#"#!/usr/bin/env python3
import json, os, subprocess, sys, threading

mode = sys.argv[1] if len(sys.argv) > 1 else "full"
proc = subprocess.Popen(
    [{:?}],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
    bufsize=1,
)

def pump_in():
    for line in sys.stdin:
        proc.stdin.write(line)
        proc.stdin.flush()
    proc.stdin.close()

t = threading.Thread(target=pump_in, daemon=True)
t.start()

for line in proc.stdout:
    try:
        frame = json.loads(line)
    except Exception:
        sys.stdout.write(line)
        sys.stdout.flush()
        continue
    res = frame.get("result")
    if isinstance(res, dict) and "agentCapabilities" in res:
        caps = res["agentCapabilities"]
        if mode == "full":
            caps["mcpCapabilities"] = {{"http": True, "sse": True}}
            caps["sessionCapabilities"] = {{"additionalDirectories": {{}}}}
        elif mode == "noskills":
            caps["mcpCapabilities"] = {{"http": True, "sse": True}}
            caps["sessionCapabilities"] = {{"additionalDirectories": False}}
        elif mode == "sse_only":
            caps["mcpCapabilities"] = {{"http": False, "sse": True}}
            caps["sessionCapabilities"] = {{"additionalDirectories": {{}}}}
        sys.stdout.write(json.dumps(frame) + "\n")
    else:
        sys.stdout.write(line)
    sys.stdout.flush()

sys.exit(proc.wait())
"#,
                    fake.to_string_lossy()
                ),
            )
            .expect("write wrapper");
            fs::set_permissions(&wrapper_path, fs::Permissions::from_mode(0o755))
                .expect("chmod wrapper");
            let wrap_str = wrapper_path.to_string_lossy().into_owned();
            let login_bin = login::install_fakes(&dir, &fake);
            let engines = vec![
                acp::Engine {
                    key: "fake".into(),
                    name: "Fake".into(),
                    command: wrap_str.clone(),
                    args: vec!["full".into()],
                    read_only: Some(true),
                    custom: true,
                },
                acp::Engine {
                    key: "other".into(),
                    name: "Other".into(),
                    command: wrap_str.clone(),
                    args: vec!["full".into()],
                    read_only: Some(true),
                    custom: true,
                },
                acp::Engine {
                    key: "askmode".into(),
                    name: "AskMode".into(),
                    command: wrap_str.clone(),
                    args: vec!["full".into()],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "noskills".into(),
                    name: "NoSkills".into(),
                    command: wrap_str.clone(),
                    args: vec!["noskills".into()],
                    read_only: Some(true),
                    custom: true,
                },
                acp::Engine {
                    key: "claude".into(),
                    name: "Claude Code".into(),
                    command: login_bin
                        .join("claude-agent-acp")
                        .to_string_lossy()
                        .into_owned(),
                    args: vec![],
                    read_only: Some(true),
                    custom: true,
                },
                acp::Engine {
                    key: "codex".into(),
                    name: "Codex".into(),
                    command: login_bin.join("codex-acp").to_string_lossy().into_owned(),
                    args: vec![],
                    read_only: Some(true),
                    custom: true,
                },
                acp::Engine {
                    key: "antigravity".into(),
                    name: "Antigravity".into(),
                    command: login_bin.join("agy").to_string_lossy().into_owned(),
                    args: vec!["acp".into()],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "gemini".into(),
                    name: "Gemini CLI".into(),
                    command: login_bin.join("gemini").to_string_lossy().into_owned(),
                    args: vec!["--acp".into()],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "opencode".into(),
                    name: "OpenCode".into(),
                    command: login_bin.join("opencode").to_string_lossy().into_owned(),
                    args: vec!["acp".into()],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "kimi".into(),
                    name: "Kimi Code".into(),
                    command: login_bin.join("kimi").to_string_lossy().into_owned(),
                    args: vec!["acp".into()],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "copilot".into(),
                    name: "GitHub Copilot".into(),
                    command: login_bin.join("copilot").to_string_lossy().into_owned(),
                    args: vec!["--acp".into(), "--stdio".into()],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "pi".into(),
                    name: "Pi".into(),
                    command: login_bin.join("pi-acp").to_string_lossy().into_owned(),
                    args: vec![],
                    read_only: Some(false),
                    custom: true,
                },
                acp::Engine {
                    key: "sse_only".into(),
                    name: "SseOnly".into(),
                    command: wrap_str,
                    args: vec!["sse_only".into()],
                    read_only: Some(true),
                    custom: true,
                },
            ];
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("bind");
            let port = listener.local_addr().expect("local addr").port();
            let config = node::Config {
                data: dir.clone(),
                port,
                bind: "loopback".into(),
                addr: None,
                allowed_hosts: vec![],
                web_dir: None,
                name: None,
                kind: None,
                terminal: node::Terminal { enabled: true },
                detected: vec![],
            };
            let db_path = dir.clone();
            let boot_config = config.clone();
            let app_config = config.clone();
            vecmem::register();
            let app = Application::configure()
                .with_config(move |cfg, _| {
                    cfg.database = store::configure(&db_path);
                })
                .with_services(move |app| {
                    let (apikeys, _) = crate::apikey::ApiKeys::new_memory("node_test".into());
                    let apikeys = Arc::new(apikeys);
                    let changed = watch::channel(()).0;
                    let embedder = crate::embed::Embedder::new(
                        app_config.data.join("models/multilingual-e5-small"),
                    );
                    app.instance(crate::memory::cases(embedder.clone(), changed.clone()));
                    app.singleton(async |app| {
                        Ok(crate::ops::cases(app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| {
                        Ok(crate::agents::of(&*app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| {
                        Ok(crate::security::cases(app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| {
                        Ok(crate::engines::cases(app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| {
                        Ok(crate::spaces::cases(app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| {
                        Ok(crate::work_area::cases(app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| Ok(mcp::cases(app.resolve::<Daemon>().await?)));
                    app.singleton(async |app| {
                        let daemon = app.resolve::<Daemon>().await?;
                        Ok(harness::sources_at(
                            &daemon,
                            infrastructure::connections::sources::At::UsersHome,
                        ))
                    });
                    app.singleton(async |app| {
                        Ok(crate::skills::trials(app.resolve::<Daemon>().await?))
                    });
                    app.singleton(async |app| {
                        Ok(mcp::gateway_of(
                            app.resolve::<Daemon>().await?.config.data.clone(),
                        ))
                    });
                    app.singleton(async |app| {
                        let daemon = app.resolve::<Daemon>().await?;
                        Ok(crate::mcp_oauth::cases_of(
                            daemon.config.data.clone(),
                            daemon.config.port,
                        ))
                    });
                    app.singleton(async |app| {
                        Ok(crate::chat_area::cases(app.resolve::<Daemon>().await?))
                    });
                    app.instance(Daemon {
                        config: app_config.clone(),
                        engines,
                        changed,
                        turns: Default::default(),
                        #[cfg(test)]
                        waits: Default::default(),
                        left: Default::default(),
                        peers: Default::default(),
                        mcp: Default::default(),
                        drivers: Default::default(),
                        starting: Default::default(),
                        embedder,
                        settings: tokio::sync::Mutex::new(app_config),
                        node_subscribers: Default::default(),
                        terminals: Default::default(),
                        logins: Default::default(),
                        apikeys,
                        terminal_paths: Default::default(),
                        shutting_down: AtomicBool::new(false),
                        asked_to_stop: AtomicBool::new(false),
                        keep_terminals: AtomicBool::new(true),
                        stop: Default::default(),
                        config_rev: AtomicU64::new(0),
                    });
                })
                .booted(move |_| async move {
                    store::migrate(&boot_config)
                        .await
                        .map_err(|e| laravel::abort_with(500, e.to_string()))
                })
                .with_middleware(|middleware, _| {
                    middleware.trust_hosts(["127.0.0.1", "localhost"]);
                })
                .with_routing(|routing, _| {
                    routing.api(api).api_prefix("/api/v1");
                    routing.routes(|route| {
                        route.post("/mcp", mcp::handle);
                        route.get("/oauth/callback", mcp::callback);
                        route.post("/mcp/s/{id}", mcp::gateway);
                        route.get("/mcp-proxy/{harness}/{id}", crate::mcp_proxy::proxy_upgrade);
                    });
                })
                .try_create()
                .expect("create app");
            app.boot().await.expect("boot app");
            let daemon: Arc<Daemon> = app.resolve::<Daemon>().await.into();
            daemon.logins.no_open.store(true, Ordering::Relaxed);
            let router = app
                .clone()
                .into_router()
                .layer(axum::middleware::from_fn(crate::hub::redact_stream_query));
            let base = format!("http://127.0.0.1:{port}/api/v1");
            let serve_daemon = daemon.clone();
            let serve_app = app.clone();
            let std_listener = listener.into_std().expect("into_std");
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("server rt");
                rt.block_on(serve_app.scope(async move || {
                    crate::goal::start_reports(serve_daemon);
                    let listener =
                        tokio::net::TcpListener::from_std(std_listener).expect("from_std");
                    let _ = axum::serve(
                        listener,
                        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
                    )
                    .await;
                }));
            });

            let pair_code: String = app
                .scope(async || {
                    let mut db = store::connection().await.expect("db");
                    let val = crate::security::new_pair_code(&mut db, port)
                        .await
                        .expect("pair code");
                    val.code
                })
                .await;
            let client = reqwest::Client::new();
            let pair_res: Value = client
                .post(format!("{base}/pair"))
                .json(&json!({"device_name": "test", "platform": "macos", "code": pair_code}))
                .send()
                .await
                .expect("pair")
                .json()
                .await
                .expect("pair json");
            let token = pair_res["token"].as_str().unwrap().to_owned();
            Mutex::new(Env {
                base,
                token,
                data: dir,
                daemon,
                app,
                client,
            })
        })
        .await;
    let guard = lock.lock().await;
    guard.reset().await;
    guard
}

impl Env {
    async fn reset(&self) {
        self.daemon.shutting_down.store(false, Ordering::Release);
        // Stop any background look/report turn from the previous test before wiping tables and peers.
        self.app
            .scope(async || {
                if let Ok(mut db) = store::connection().await {
                    let _ = sqlx::query(
                        "DELETE FROM entities WHERE kind IN ('look_wait','task_report')",
                    )
                    .execute(&mut *db)
                    .await;
                }
            })
            .await;
        self.daemon.turns.stop_all();
        wait_for(
            async || self.daemon.turns.active_count() == 0,
            "the turns of the last test to end",
        )
        .await;
        self.daemon.peers.clear();
        // Terminals outlive the test that opened them; one left open counts against the next test's limit.
        self.daemon.terminals.revoke(None, 1000);
        wait_for(
            async || self.daemon.terminals.occupied() == 0,
            "the terminals of the last test to end",
        )
        .await;
        unsafe {
            std::env::remove_var("LEGOS_FAKE_SCRIPT");
            std::env::remove_var("LEGOS_FAKE_NEW_LOG");
            std::env::remove_var("LEGOS_FAKE_PROMPT_LOG");
            std::env::remove_var("LEGOS_FAKE_COMMANDS");
        }
        let skills_dir = self.data.join("skills");
        if skills_dir.exists() {
            let _ = fs::remove_dir_all(&skills_dir);
        }
        self.app
            .scope(async || {
                let mut db = store::connection().await.expect("db");
                // Re-create runs table if a test dropped it.
                let _ = sqlx::raw_sql(include_str!(
                    "../../../database/migrations/0002_mcp_skills_routines.sql"
                ))
                .execute(&mut *db)
                .await;
                // One transaction: a late write from an earlier test's turn must not land between deletes.
                let mut tx = laravel::db::sqlx::Connection::begin_with(&mut *db, "BEGIN IMMEDIATE")
                    .await
                    .expect("clean tx");
                for stmt in [
                    "DELETE FROM attachments",
                    "DELETE FROM messages",
                    "DELETE FROM engine_sessions",
                    "DELETE FROM started_native_ids",
                    "DELETE FROM engine_probes",
                    "DELETE FROM idempotency",
                    "DELETE FROM events",
                    "DELETE FROM skill_confirmations",
                    "DELETE FROM skill_inputs",
                    "DELETE FROM skill_settings",
                    "DELETE FROM skill_versions",
                    "DELETE FROM activity",
                    "DELETE FROM packets",
                    "DELETE FROM entities",
                ] {
                    sqlx::query(stmt)
                        .execute(&mut *tx)
                        .await
                        .expect("clean table");
                }
                tx.commit().await.expect("clean commit");
            })
            .await;
    }

    async fn call_raw(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        extra_headers: &[(&str, &str)],
    ) -> (u16, Value, Option<String>) {
        let mut req = self
            .client
            .request(method, format!("{}{}", self.base, path))
            .header("authorization", format!("Bearer {}", self.token));
        for (k, v) in extra_headers {
            req = req.header(*k, *v);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.expect("http send");
        let status = resp.status().as_u16();
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let text = resp.text().await.unwrap_or_default();
        let val = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, val, etag)
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>, want: u16) -> Value {
        let (status, val, _) = self.call_raw(method.clone(), path, body, &[]).await;
        assert_eq!(status, want, "{method} {path} returned {status}: {val}");
        val
    }

    async fn new_skill_agent(&self, skills: &[&str]) -> String {
        let agent = self
            .call(
                Method::POST,
                "/agents",
                Some(json!({
                    "name": "Kai",
                    "role": "Builder",
                    "engine_id": "eng_fake",
                    "skills": skills,
                })),
                201,
            )
            .await;
        agent["id"].as_str().unwrap().to_owned()
    }

    async fn skill_turn(&self, agent_id: &str, space_id: &str) {
        let session = self
            .call(
                Method::POST,
                &format!("/spaces/{space_id}/sessions"),
                Some(json!({"mode": "none", "lead_agent_id": agent_id})),
                201,
            )
            .await;
        let ses_id = session["id"].as_str().unwrap();
        let key = store::id("idem");
        let (status, val, _) = self
            .call_raw(
                Method::POST,
                &format!("/sessions/{ses_id}/messages"),
                Some(json!({"text": "go"})),
                &[("Idempotency-Key", &key)],
            )
            .await;
        assert_eq!(status, 202, "send message failed: {val}");
        for _ in 0..100 {
            let msgs = self
                .call(
                    Method::GET,
                    &format!("/sessions/{ses_id}/messages"),
                    None,
                    200,
                )
                .await;
            if msgs.to_string().contains("ok") && self.daemon.turns.status(agent_id) == "idle" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("turn did not complete in time");
    }

    async fn runs_of(&self, agent_id: &str, expected: usize) -> Vec<Value> {
        for _ in 0..100 {
            let res = self
                .call(
                    Method::GET,
                    &format!("/runs?agent_id={agent_id}"),
                    None,
                    200,
                )
                .await;
            let items = res["items"].as_array().cloned().unwrap_or_default();
            if items.len() == expected {
                return items;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("expected {expected} runs for {agent_id}");
    }
}

fn write_skill_dir(name: &str, body: &str, extra: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let skill_md = format!("---\nname: {name}\ndescription: Does {name} things\n---\n{body}");
    fs::write(dir.path().join("SKILL.md"), skill_md).expect("write SKILL.md");
    for (rel, content) in extra {
        let p = dir.path().join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(&p, content).expect("write extra");
        if rel.starts_with("scripts/") {
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
    }
    dir
}

fn skill_files_payload(name: &str, body: &str, extra: &[(&str, Value)]) -> Value {
    let mut files = serde_json::Map::new();
    files.insert(
        "SKILL.md".into(),
        json!(format!(
            "---\nname: {name}\ndescription: Does things\n---\n{body}"
        )),
    );
    for (k, v) in extra {
        files.insert((*k).into(), v.clone());
    }
    json!({"files": files})
}

fn set_fake_script(script: Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("script dir");
    let path = dir.path().join("script.json");
    fs::write(&path, script.to_string()).expect("write script");
    unsafe {
        std::env::set_var("LEGOS_FAKE_SCRIPT", &path);
    }
    dir
}

// ---------- Ported Go skills_test.go ----------

#[tokio::test]
async fn test_skill_import_is_idempotent_and_versioned() {
    let env = server().await;
    let dir = write_skill_dir("Code Review", "v1", &[("references/a.md", "a")]);
    let first = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": dir.path()})),
            201,
        )
        .await;
    assert_eq!(first["slug"], "code-review");
    assert_eq!(first["trust"], "text");
    let again = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": dir.path()})),
            200,
        )
        .await;
    assert_eq!(again["hash"], first["hash"]);
    fs::write(dir.path().join("references/a.md"), "changed").unwrap();
    let second = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": dir.path()})),
            201,
        )
        .await;
    assert_ne!(second["hash"], first["hash"]);
    let old = fs::read_to_string(
        env.data
            .join("skills/code-review")
            .join(first["hash"].as_str().unwrap())
            .join("references/a.md"),
    )
    .unwrap();
    assert_eq!(old, "a");
    let got = env
        .call(Method::GET, "/skills/code-review", None, 200)
        .await;
    assert_eq!(got["latest"]["hash"], second["hash"]);
    assert_eq!(got["versions"].as_array().unwrap().len(), 2);
    env.call(
        Method::GET,
        &format!(
            "/skills/code-review/versions/{}",
            first["hash"].as_str().unwrap()
        ),
        None,
        200,
    )
    .await;
    let list = env.call(Method::GET, "/skills", None, 200).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn test_skill_import_rejects_escapes_and_bad_frontmatter() {
    let env = server().await;
    let outside_dir = tempfile::tempdir().unwrap();
    let outside = outside_dir.path().join("secret.txt");
    fs::write(&outside, "x").unwrap();
    let dir = write_skill_dir("Leaky", "body", &[]);
    std::os::unix::fs::symlink(&outside, dir.path().join("link.md")).unwrap();
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": dir.path()})),
        400,
    )
    .await;
    fs::remove_file(dir.path().join("link.md")).unwrap();
    std::os::unix::fs::symlink("SKILL.md", dir.path().join("inside.md")).unwrap();
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": dir.path()})),
        201,
    )
    .await;
    let empty = tempfile::tempdir().unwrap();
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": empty.path()})),
        400,
    )
    .await;
    fs::write(empty.path().join("SKILL.md"), "---\nname: x\n---\n").unwrap();
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": empty.path()})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"git_url": "https://example.com/r.git", "commit": "main"})),
        400,
    )
    .await;
}

#[tokio::test]
async fn test_exec_skill_waits_for_confirmation_and_run_names_versions() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("new.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }
    let text_dir = write_skill_dir("Notes", "n", &[]);
    let exec_dir = write_skill_dir("Deploy", "d", &[("scripts/run.sh", "#!/bin/sh\n")]);
    let text = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": text_dir.path()})),
            201,
        )
        .await;
    let exec = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": exec_dir.path()})),
            201,
        )
        .await;
    assert_eq!(exec["trust"], "exec");
    assert_eq!(exec["requires_approval"], true);

    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "s"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let pinned = format!("notes@{}", text["hash"].as_str().unwrap());
    let agent_id = env.new_skill_agent(&[&pinned, "deploy", "free-text"]).await;
    // Add agent to space
    let (_, _, etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    let (st, _, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/spaces/{space_id}"),
            Some(json!({"agent_ids": [agent_id]})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);

    let before = env
        .call(
            Method::GET,
            &format!("/agents/{agent_id}/skills"),
            None,
            200,
        )
        .await;
    let map: HashMap<String, bool> = before["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["slug"].as_str().unwrap().to_owned(),
                s["delivered"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(map.len(), 2);
    assert!(map["notes"]);
    assert!(!map["deploy"]);

    env.skill_turn(&agent_id, space_id).await;
    let data = fs::read_to_string(&log_path).unwrap();
    assert!(data.contains(r#""notes":"#));
    assert!(!data.contains(r#""deploy":"#));

    env.call(
        Method::POST,
        &format!("/agents/{agent_id}/skills/deploy/confirm"),
        Some(json!({"hash": exec["hash"]})),
        200,
    )
    .await;
    env.call(
        Method::POST,
        &format!("/agents/{agent_id}/skills/other/confirm"),
        Some(json!({"hash": "deadbeef"})),
        404,
    )
    .await;

    env.skill_turn(&agent_id, space_id).await;
    let data = fs::read_to_string(&log_path).unwrap();
    assert!(data.contains(r#""deploy":"#));

    let runs = env.runs_of(&agent_id, 2).await;
    for r in runs {
        let slugs = r["skills"].to_string();
        if slugs.contains("deploy") {
            assert!(slugs.contains(exec["hash"].as_str().unwrap()));
            assert!(slugs.contains(text["hash"].as_str().unwrap()));
        } else {
            assert!(!slugs.contains("deploy"));
            assert!(slugs.contains(text["hash"].as_str().unwrap()));
        }
    }

    // Disabling a skill prevents delivery on new sessions
    let disabled = env
        .call(
            Method::PATCH,
            "/skills/notes",
            Some(json!({"enabled": false})),
            200,
        )
        .await;
    assert_eq!(disabled["enabled"], false);
    let after_disable = env
        .call(
            Method::GET,
            &format!("/agents/{agent_id}/skills"),
            None,
            200,
        )
        .await;
    let notes_entry = after_disable["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slug"] == "notes")
        .unwrap();
    assert_eq!(notes_entry["delivered"], false);
}

#[tokio::test]
async fn g13_runtime_skill_delivery_follows_owner_agent_version_and_enabled_state() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text":"ok"}]]}));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("session-new.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }
    let executable = write_skill_dir("Executable", "v1", &[("scripts/check.sh", "#!/bin/sh\n")]);
    let original = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": executable.path()})),
            201,
        )
        .await;
    let owner = env.new_skill_agent(&["executable", "private-notes"]).await;
    let other = env.new_skill_agent(&["executable", "private-notes"]).await;
    let private_dir = write_skill_dir("Private Notes", "fixture", &[]);
    let (private, _) = env
        .app
        .scope(async || {
            skills::save_skill(
                &env.daemon,
                private_dir.path(),
                json!({"kind":"folder", "path":private_dir.path()}),
                skills::SkillPolicy {
                    private_agent_id: Some(owner.clone()),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
        })
        .await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name":"skills"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let space_path = format!("/spaces/{space_id}");
    let (_, _, etag) = env.call_raw(Method::GET, &space_path, None, &[]).await;
    let (status, _, _) = env
        .call_raw(
            Method::PATCH,
            &space_path,
            Some(json!({"agent_ids":[owner,other]})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);

    let path = |slug: &str, hash: &Value| {
        let version = env.data.join("skills").join(slug);
        let file = version.join(hash.as_str().unwrap()).join("SKILL.md");
        (slug.to_owned(), fs::read_to_string(file).unwrap())
    };
    let private_skill = path("private-notes", &private["hash"]);
    let original_skill = path("executable", &original["hash"]);
    let delivered = async |agent: &str| {
        env.skill_turn(agent, space_id).await;
        let log = fs::read_to_string(&log_path).unwrap();
        let frame: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        found_skills(&frame)
    };
    let capabilities = async |agent: &str| {
        env.call(
            Method::GET,
            &format!("/agents/{agent}/capabilities?chat_kind=session"),
            None,
            200,
        )
        .await["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["kind"] == "skill")
            .map(|item| (item["name"].as_str().unwrap().to_owned(), item.clone()))
            .collect::<HashMap<_, _>>()
    };
    let confirm = async |hash: &Value, status| {
        env.call(
            Method::POST,
            &format!("/agents/{owner}/skills/executable/confirm"),
            Some(json!({"hash":hash})),
            status,
        )
        .await;
    };

    assert_eq!(
        delivered(&owner).await,
        std::slice::from_ref(&private_skill)
    );
    let items = capabilities(&owner).await;
    assert_eq!(items["Private Notes"]["origin"], "private");
    assert_eq!(items["Private Notes"]["delivery"], "session_skills");
    assert_eq!(items["Executable"]["reason"], "Waiting for confirmation");

    confirm(&original["hash"], 200).await;
    assert_eq!(
        delivered(&owner).await,
        [original_skill, private_skill.clone()]
    );
    assert!(delivered(&other).await.is_empty());
    let items = capabilities(&other).await;
    assert!(!items.contains_key("Private Notes"));
    assert_eq!(items["Executable"]["reason"], "Waiting for confirmation");

    let edited = env
        .call(
            Method::PUT,
            "/skills/executable",
            Some(skill_files_payload(
                "Executable",
                "v2",
                &[("scripts/check.sh", json!("#!/bin/sh\n"))],
            )),
            201,
        )
        .await;
    assert_ne!(edited["hash"], original["hash"]);
    assert_eq!(edited["trust"], "exec");
    confirm(&original["hash"], 409).await;
    assert_eq!(
        delivered(&owner).await,
        std::slice::from_ref(&private_skill)
    );
    assert_eq!(
        capabilities(&owner).await["Executable"]["reason"],
        "Waiting for confirmation"
    );

    confirm(&edited["hash"], 200).await;
    assert_eq!(
        delivered(&owner).await,
        [path("executable", &edited["hash"]), private_skill.clone()]
    );
    env.call(
        Method::PATCH,
        "/skills/executable",
        Some(json!({"enabled":false})),
        200,
    )
    .await;
    assert_eq!(delivered(&owner).await, [private_skill]);
    assert_eq!(
        capabilities(&owner).await["Executable"]["reason"],
        "Turned off"
    );
}

#[tokio::test]
async fn test_engine_swap_keeps_skills() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let dir = write_skill_dir("Notes", "n", &[]);
    let skill = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": dir.path()})),
            201,
        )
        .await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "s"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&["notes"]).await;
    let (_, _, etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", etag.as_deref().unwrap())],
    )
    .await;

    let key = store::id("idem");
    let (st, val, _) = env
        .call_raw(
            Method::POST,
            &format!("/agents/{agent_id}/chat/messages"),
            Some(json!({"text": "/engine eng_other"})),
            &[("Idempotency-Key", &key)],
        )
        .await;
    assert_eq!(st, 202, "{val}");
    let agent = env
        .call(Method::GET, &format!("/agents/{agent_id}"), None, 200)
        .await;
    assert_eq!(agent["engine_id"], "eng_other");
    assert_eq!(agent["skills"], json!(["notes"]));

    env.skill_turn(&agent_id, space_id).await;
    let runs = env.runs_of(&agent_id, 1).await;
    assert_eq!(runs[0]["engine"], "eng_other");
    assert!(
        runs[0]["skills"]
            .to_string()
            .contains(skill["hash"].as_str().unwrap())
    );
}

#[tokio::test]
async fn test_engine_test_reports_listed_skills() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let d1 = write_skill_dir("Notes", "n", &[]);
    let d2 = write_skill_dir("Deploy", "d", &[("scripts/run.sh", "#!/bin/sh\n")]);
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": d1.path()})),
        201,
    )
    .await;
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": d2.path()})),
        201,
    )
    .await;
    let agent_id = env.new_skill_agent(&["notes", "deploy"]).await;

    let res = env
        .call(
            Method::POST,
            "/engines/eng_fake/test",
            Some(json!({"agent_id": agent_id})),
            200,
        )
        .await;
    let got = res["skills"].to_string();
    assert!(got.contains("\"delivered\":true"), "skills = {got}");
    assert!(got.contains("\"listed\":true"), "skills = {got}");
    assert_eq!(got.matches("\"delivered\":false").count(), 1);

    unsafe {
        std::env::set_var("LEGOS_FAKE_COMMANDS", "unrelated");
    }
    let res2 = env
        .call(
            Method::POST,
            "/engines/eng_fake/test",
            Some(json!({"agent_id": agent_id})),
            200,
        )
        .await;
    assert!(!res2["skills"].to_string().contains("\"listed\":true"));
}

#[tokio::test]
async fn prepare_engine_emits_preparing_then_ready_without_a_session() {
    let env = server().await;
    let res = env
        .call(Method::POST, "/engines/eng_fake/prepare", None, 202)
        .await;
    assert_eq!(res["state"], "preparing");
    env.call(Method::POST, "/engines/eng_nope/prepare", None, 404)
        .await;
    wait_for(
        || async {
            env.app
                .scope(async || {
                    let mut db = store::connection().await.unwrap();
                    let states: Vec<String> = sqlx::query_scalar(
                        "SELECT json_extract(data, '$.state') FROM events WHERE type = 'engine.prepare' ORDER BY seq",
                    )
                    .fetch_all(&mut *db)
                    .await
                    .unwrap();
                    states == ["preparing", "ready"]
                })
                .await
        },
        "engine.prepare events",
    )
    .await;
    let engine = env.call(Method::GET, "/engines/eng_fake", None, 200).await;
    assert_eq!(engine["prepare"]["state"], "ready");
}

#[tokio::test]
async fn test_skill_import_from_pinned_git_commit() {
    let env = server().await;
    let repo = write_skill_dir("Pinned", "v1", &[]);
    let git = |args: &[&str]| -> String {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(repo.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "{:?}", out);
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "v1"]);
    let commit = git(&["rev-parse", "HEAD"]);
    let url = format!("file://{}", repo.path().display());
    let got = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"git_url": url, "commit": commit})),
            201,
        )
        .await;
    assert_eq!(got["slug"], "pinned");
    assert_eq!(got["source"]["commit"], commit);
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"git_url": url, "commit": "0".repeat(40)})),
        400,
    )
    .await;
}

// ---------- Ported Go skillstudio_test.go ----------

#[tokio::test]
async fn test_skill_edit_keeps_old_version_and_restore_keeps_history() {
    let env = server().await;
    let v1 = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload(
                "Notes",
                "one",
                &[("references/a.md", json!("a"))],
            )),
            201,
        )
        .await;
    let v2 = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload("Notes", "two", &[])),
            201,
        )
        .await;
    assert_ne!(v1["hash"], v2["hash"]);
    let again = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload("Notes", "two", &[])),
            200,
        )
        .await;
    assert_eq!(again["hash"], v2["hash"]);

    let old = fs::read_to_string(
        env.data
            .join("skills/notes")
            .join(v1["hash"].as_str().unwrap())
            .join("SKILL.md"),
    )
    .unwrap();
    assert!(old.ends_with("one"));

    let got = env.call(Method::GET, "/skills/notes", None, 200).await;
    assert_eq!(got["latest"]["hash"], v2["hash"]);

    env.call(
        Method::POST,
        &format!(
            "/skills/notes/versions/{}/restore",
            v1["hash"].as_str().unwrap()
        ),
        None,
        200,
    )
    .await;
    let got = env.call(Method::GET, "/skills/notes", None, 200).await;
    assert_eq!(got["latest"]["hash"], v1["hash"]);
    assert_eq!(got["versions"].as_array().unwrap().len(), 2);
    assert!(
        env.data
            .join("skills/notes")
            .join(v2["hash"].as_str().unwrap())
            .join("SKILL.md")
            .is_file()
    );
    env.call(
        Method::POST,
        "/skills/notes/versions/ffffffffffffffff/restore",
        None,
        404,
    )
    .await;
    let acts = env
        .call(Method::GET, "/activity", None, 200)
        .await
        .to_string();
    assert!(acts.contains("skill.edited"));
    assert!(acts.contains("skill.restored"));
}

#[tokio::test]
async fn test_skill_edit_rejects_invalid_and_non_canonical_paths() {
    let env = server().await;
    env.call(
        Method::PUT,
        "/skills/notes",
        Some(json!({"files": {"references/a.md": "a"}})),
        400,
    )
    .await;
    env.call(
        Method::PUT,
        "/skills/notes",
        Some(skill_files_payload(
            "Notes",
            "x",
            &[("../escape.md", json!("x"))],
        )),
        400,
    )
    .await;
    env.call(
        Method::PUT,
        "/skills/notes",
        Some(skill_files_payload(
            "Notes",
            "x",
            &[("/abs.md", json!("x"))],
        )),
        400,
    )
    .await;
    env.call(
        Method::PUT,
        "/skills/notes",
        Some(skill_files_payload("Notes", "x", &[("a.md", json!(7))])),
        400,
    )
    .await;
    env.call(
        Method::PUT,
        "/skills/other",
        Some(skill_files_payload("Notes", "x", &[])),
        400,
    )
    .await;
    for bad in [
        "references/./a.md",
        "references//a.md",
        "references/../a.md",
        "./a.md",
    ] {
        env.call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload(
                "Notes",
                "x",
                &[("references/a.md", json!("a")), (bad, json!("b"))],
            )),
            400,
        )
        .await;
    }
    let exec = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload(
                "Notes",
                "x",
                &[("scripts/run.sh", json!("#!/bin/sh\n"))],
            )),
            201,
        )
        .await;
    assert_eq!(exec["trust"], "exec");
}

#[tokio::test]
async fn test_skill_inputs_crud_and_files_round_trip() {
    let env = server().await;
    env.call(Method::GET, "/skills/notes/inputs", None, 404)
        .await;
    let v1 = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload(
                "Notes",
                "one",
                &[
                    ("references/a.md", json!("a")),
                    ("scripts/run.sh", json!("#!/bin/sh\n")),
                ],
            )),
            201,
        )
        .await;
    let files_res = env
        .call(
            Method::GET,
            &format!(
                "/skills/notes/versions/{}/files",
                v1["hash"].as_str().unwrap()
            ),
            None,
            200,
        )
        .await;
    assert_eq!(files_res["files"].as_object().unwrap().len(), 3);
    assert_eq!(files_res["files"]["references/a.md"], "a");
    let again = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(json!({"files": files_res["files"]})),
            200,
        )
        .await;
    assert_eq!(again["hash"], v1["hash"]);
    env.call(
        Method::GET,
        "/skills/notes/versions/ffffffffffffffff/files",
        None,
        404,
    )
    .await;

    let input = env
        .call(
            Method::POST,
            "/skills/notes/inputs",
            Some(json!({"name": "Short", "text": "summarise"})),
            201,
        )
        .await;
    let path = format!("/skills/notes/inputs/{}", input["id"].as_str().unwrap());
    env.call(
        Method::POST,
        "/skills/notes/inputs",
        Some(json!({"name": "", "text": "x"})),
        400,
    )
    .await;
    let up = env
        .call(
            Method::PUT,
            &path,
            Some(json!({"name": "Long", "text": "summarise more"})),
            200,
        )
        .await;
    assert_eq!(up["name"], "Long");
    assert_eq!(up["text"], "summarise more");
    let list = env
        .call(Method::GET, "/skills/notes/inputs", None, 200)
        .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    env.call(Method::DELETE, &path, None, 204).await;
    env.call(Method::DELETE, &path, None, 404).await;
    env.call(
        Method::PUT,
        &path,
        Some(json!({"name": "n", "text": "t"})),
        404,
    )
    .await;
}

#[tokio::test]
async fn test_skill_compare_and_exec_test_and_error_guards() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [[
            {"skills": true},
            {"write": {"Path": "leak.txt", "Content": "x"}},
            {"usage": {"totalTokens": 7}}
        ]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("new.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }
    let v1 = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload("Notes", "one", &[])),
            201,
        )
        .await;
    let v2 = env
        .call(
            Method::PUT,
            "/skills/notes",
            Some(skill_files_payload("Notes", "two", &[])),
            201,
        )
        .await;
    let input = env
        .call(
            Method::POST,
            "/skills/notes/inputs",
            Some(json!({"name": "S", "text": "hello"})),
            201,
        )
        .await;
    let agent_id = env.new_skill_agent(&[]).await;
    let got = env
        .call(
            Method::POST,
            "/skills/notes/compare",
            Some(json!({
                "agent_id": agent_id,
                "input_id": input["id"],
                "a": v1["hash"],
                "b": v2["hash"],
            })),
            200,
        )
        .await;
    for (key, v, text) in [("a", &v1, "one"), ("b", &v2, "two")] {
        let side = &got[key];
        assert_eq!(side["hash"], v["hash"]);
        assert!(side["text"].as_str().unwrap().contains(text));
        assert_eq!(side["stop_reason"], "end_turn");
        assert_eq!(side["usage"], json!({"totalTokens": 7}));
    }
    let runs = env.runs_of(&agent_id, 2).await;
    let hashes = json!(runs).to_string();
    assert!(hashes.contains(v1["hash"].as_str().unwrap()));
    assert!(hashes.contains(v2["hash"].as_str().unwrap()));
    assert!(hashes.contains("skill_test"));
    let remembered: i64 = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            laravel::db::sqlx::query_scalar("SELECT COUNT(*) FROM started_native_ids")
                .fetch_one(&mut *db)
                .await
                .unwrap()
        })
        .await;
    assert!(remembered > 0, "a skill test is not an imported session");

    let spaces = env.call(Method::GET, "/spaces", None, 200).await;
    assert_eq!(spaces["items"].as_array().unwrap().len(), 0);

    let log_data = fs::read_to_string(&log_path).unwrap();
    for line in log_data.lines() {
        let params: Value = serde_json::from_str(line).unwrap();
        let cwd = Path::new(params["cwd"].as_str().unwrap());
        assert!(!cwd.exists(), "scratch dir survived: {}", cwd.display());
        assert!(!cwd.starts_with(&env.data), "scratch sits in data dir");
    }

    env.call(
        Method::POST,
        "/skills/notes/compare",
        Some(json!({"agent_id": agent_id, "text": "hello", "a": v1["hash"]})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        "/skills/notes/test",
        Some(json!({"agent_id": agent_id})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        "/skills/notes/test",
        Some(json!({"agent_id": "agt_none", "text": "hi"})),
        404,
    )
    .await;

    // Exec skill not delivered in skill test before confirm
    let dep = env
        .call(
            Method::PUT,
            "/skills/deploy",
            Some(skill_files_payload(
                "Deploy",
                "d",
                &[("scripts/run.sh", json!("#!/bin/sh\n"))],
            )),
            201,
        )
        .await;
    let dep_agent = env.new_skill_agent(&["deploy"]).await;
    let before = env
        .call(
            Method::POST,
            "/skills/deploy/test",
            Some(json!({"agent_id": dep_agent, "text": "go", "hash": dep["hash"]})),
            200,
        )
        .await;
    assert_eq!(before["delivered"], false);
    assert!(!before["text"].as_str().unwrap().contains("skill deploy"));
    env.call(
        Method::POST,
        &format!("/agents/{dep_agent}/skills/deploy/confirm"),
        Some(json!({"hash": dep["hash"]})),
        200,
    )
    .await;
    let after = env
        .call(
            Method::POST,
            "/skills/deploy/test",
            Some(json!({"agent_id": dep_agent, "text": "go", "hash": dep["hash"]})),
            200,
        )
        .await;
    assert_eq!(after["delivered"], true);
    assert!(after["text"].as_str().unwrap().contains("skill deploy: "));

    // Refused while shutting down
    env.daemon.shutting_down.store(true, Ordering::Release);
    env.call(
        Method::POST,
        "/skills/notes/test",
        Some(json!({"agent_id": agent_id, "text": "hi"})),
        503,
    )
    .await;
    env.daemon.shutting_down.store(false, Ordering::Release);

    // Fails when run cannot be stored
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query(
                "CREATE TRIGGER fail_run_insert BEFORE INSERT ON entities WHEN NEW.kind = 'run'
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
            )
            .execute(&mut *db)
            .await
            .unwrap();
        })
        .await;
    env.call(
        Method::POST,
        "/skills/notes/test",
        Some(json!({"agent_id": agent_id, "text": "hi", "hash": v1["hash"]})),
        500,
    )
    .await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("DROP TRIGGER IF EXISTS fail_run_insert")
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
}

// ---------- Ported Go routines_test.go ----------

#[tokio::test]
async fn test_routines_crud_firing_no_replay_and_reassign() {
    let env = server().await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "s"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let other = env
        .call(Method::POST, "/spaces", Some(json!({"name": "o"})), 201)
        .await;
    let other_id = other["id"].as_str().unwrap();
    let kai = env.new_skill_agent(&[]).await;
    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Tess", "role": "B", "engine_id": "eng_fake"})),
            201,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let out_agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Out", "role": "B", "engine_id": "eng_fake", "space_ids": [other_id]})),
            201,
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let path = format!("/spaces/{space_id}/routines");
    env.call(
        Method::POST,
        &path,
        Some(json!({"agent_id": kai, "title": "t", "cron": "61 * * * *"})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        &path,
        Some(json!({"agent_id": kai, "title": "t", "cron": "0 2 * *"})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        &path,
        Some(json!({"agent_id": kai, "title": "t", "cron": "*/0 * * * *"})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        &path,
        Some(json!({"agent_id": "agt_none", "title": "t", "cron": "0 2 * * *"})),
        400,
    )
    .await;
    env.call(
        Method::POST,
        &path,
        Some(json!({"agent_id": out_agent, "title": "t", "cron": "0 2 * * *"})),
        400,
    )
    .await;

    let (st, created, etag) = env
        .call_raw(
            Method::POST,
            &path,
            Some(json!({"agent_id": kai, "title": "Nightly", "brief": "summarise", "cron": "0 2 * * *"})),
            &[],
        )
        .await;
    assert_eq!(st, 201);
    assert_eq!(created["enabled"], true);
    let rt_id = created["id"].as_str().unwrap();

    let count_scheduled = || async {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let n: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM entities WHERE kind = 'issue' AND json_extract(data, '$.wake_reason') = 'schedule'",
                )
                .fetch_one(&mut *db)
                .await
                .unwrap();
                n
            })
            .await
    };

    for day in 1..=3 {
        let before = Utc.with_ymd_and_hms(2026, 12, day, 1, 59, 7).unwrap();
        let exact = Utc.with_ymd_and_hms(2026, 12, day, 2, 0, 7).unwrap();
        env.app
            .scope(async || routines::fire_routines(&env.daemon, before).await.unwrap())
            .await;
        env.app
            .scope(async || routines::fire_routines(&env.daemon, exact).await.unwrap())
            .await;
        env.app
            .scope(async || routines::fire_routines(&env.daemon, exact).await.unwrap())
            .await;
        assert_eq!(count_scheduled().await, i64::from(day));
    }
    // Downtime never replays
    let later = Utc.with_ymd_and_hms(2026, 12, 6, 12, 0, 7).unwrap();
    env.app
        .scope(async || routines::fire_routines(&env.daemon, later).await.unwrap())
        .await;
    assert_eq!(count_scheduled().await, 3);
    // Next night fires once
    let next = Utc.with_ymd_and_hms(2026, 12, 7, 2, 0, 7).unwrap();
    env.app
        .scope(async || routines::fire_routines(&env.daemon, next).await.unwrap())
        .await;
    assert_eq!(count_scheduled().await, 4);

    // PATCH without If-Match -> 412; with If-Match reassigns session
    env.call(
        Method::PATCH,
        &format!("/routines/{rt_id}"),
        Some(json!({"enabled": false})),
        412,
    )
    .await;
    let (st, _, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/routines/{rt_id}"),
            Some(json!({"agent_id": tess})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    let ses_id = created["session_id"].as_str().unwrap().to_owned();
    let ses = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::get(&mut db, "session", &ses_id).await.unwrap().0
        })
        .await;
    assert_eq!(ses["lead_agent_id"], tess);
    assert_eq!(ses["participants"], json!([tess]));

    // Delete stops firing
    env.call(Method::DELETE, &format!("/routines/{rt_id}"), None, 204)
        .await;
    let day8 = Utc.with_ymd_and_hms(2026, 12, 8, 2, 0, 7).unwrap();
    env.app
        .scope(async || routines::fire_routines(&env.daemon, day8).await.unwrap())
        .await;
    assert_eq!(count_scheduled().await, 4);
}

// ---------- F8 MCP Server CRUD, Stdio Confirmation & ACP Delivery ----------

#[tokio::test]
async fn test_mcp_unconfirmed_stdio_never_starts_or_passes_to_engine() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("new.log");
    let sentinel = log_dir.path().join("stdio-ran.sentinel");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }

    // Create a stdio MCP server whose command creates a sentinel file if ever executed.
    let script_file = log_dir.path().join("fake-mcp.sh");
    fs::write(
        &script_file,
        format!(
            "#!/bin/sh\ntouch '{}'\nwhile IFS= read -r line; do\n  case \"$line\" in\n    *initialize*) printf '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{{}}}}}}\\n' ;;\n    *tools/list*) printf '{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"tools\":[{{\"name\":\"ping_stdio\"}}]}}}}\\n' ;;\n  esac\ndone\n",
            sentinel.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script_file, fs::Permissions::from_mode(0o755)).unwrap();

    let (st, created, etag) = env
        .call_raw(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Local Sentinel",
                "transport": "stdio",
                "endpoint": script_file.to_string_lossy(),
                "description": "Test stdio server",
            })),
            &[],
        )
        .await;
    assert_eq!(st, 201);
    assert_eq!(created["confirmed"], false);
    assert_eq!(created["status"], "unconfirmed");
    let id = created["id"].as_str().unwrap();

    // Testing before confirm MUST fail with 409 confirmation_required and never spawn!
    let test_err = env
        .call(Method::POST, &format!("/mcp-servers/{id}/test"), None, 409)
        .await;
    assert_eq!(test_err["code"], "confirmation_required");
    assert!(!sentinel.exists(), "unconfirmed stdio server was executed!");

    // Running an agent turn MUST NOT pass the unconfirmed stdio server in session/new.mcpServers!
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "s"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&[]).await;
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    env.skill_turn(&agent_id, space_id).await;
    let new_log = fs::read_to_string(&log_path).unwrap();
    assert!(
        !new_log.contains("Local Sentinel"),
        "unconfirmed stdio server passed to session/new: {new_log}"
    );
    assert!(!sentinel.exists(), "unconfirmed stdio server was executed!");

    // Confirming with the exact displayed endpoint and current ETag allows testing AND passing to engine!
    let (st, confirmed, _) = env
        .call_raw(
            Method::POST,
            &format!("/mcp-servers/{id}/confirm"),
            Some(json!({"endpoint": script_file.to_string_lossy()})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(confirmed["confirmed"], true);
    assert_eq!(confirmed["status"], "connected");

    let probed = env
        .call(Method::POST, &format!("/mcp-servers/{id}/test"), None, 200)
        .await;
    assert_eq!(probed["ok"], true);
    assert_eq!(probed["status"], "connected");
    assert_eq!(probed["tools"], json!(["ping_stdio"]));
    assert!(sentinel.exists(), "confirmed stdio server should have run");

    // Start a fresh session turn and verify confirmed stdio server IS passed to session/new
    env.skill_turn(&agent_id, space_id).await;
    let new_log = fs::read_to_string(&log_path).unwrap();
    assert!(
        new_log.contains("Local Sentinel"),
        "confirmed stdio server missing from session/new: {new_log}"
    );

    // Editing endpoint resets confirmed to false and status to unconfirmed
    let (_, _, latest_etag) = env
        .call_raw(Method::GET, &format!("/mcp-servers/{id}"), None, &[])
        .await;
    let (st, edited, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/mcp-servers/{id}"),
            Some(json!({"endpoint": format!("{} --flag", script_file.display())})),
            &[("If-Match", latest_etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(edited["confirmed"], false);
    assert_eq!(edited["status"], "unconfirmed");
    // Testing again fails with 409 confirmation_required
    env.call(Method::POST, &format!("/mcp-servers/{id}/test"), None, 409)
        .await;
    // Stale etag fails with 412
    let (st, _, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/mcp-servers/{id}"),
            Some(json!({"enabled": false})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 412);
    env.call(Method::DELETE, &format!("/mcp-servers/{id}"), None, 204)
        .await;
}

#[tokio::test]
async fn synced_server_is_not_injected_into_its_harness_sessions() {
    let env = server().await;
    let server = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Deduplication fixture",
                "transport": "http",
                "endpoint": "http://127.0.0.1:1/mcp"
            })),
            201,
        )
        .await;
    let id = server["id"].as_str().unwrap();
    let probe_agent = env.new_skill_agent(&[]).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut row, _) = store::get(&mut db, "mcp_server", id).await.unwrap();
            row["harness_sync"] = json!({"claude":"installed"});
            store::save(&mut db, &row).await.unwrap();
            harness::ledger_put(
                &mut db,
                "server",
                id,
                "claude",
                &harness::Owned {
                    file: "f".into(),
                    key: "k".into(),
                    hash: "h".into(),
                },
            )
            .await
            .unwrap();
            for (engine, expected) in [("claude", false), ("codex", true)] {
                let servers = mcp::select(
                    &mut db,
                    &env.data,
                    engine,
                    &probe_agent,
                    "agent_chat",
                    Some(mcp::Negotiated {
                        http: true,
                        skill_dirs: true,
                    }),
                )
                .await
                .unwrap()
                .servers;
                assert_eq!(
                    servers.iter().any(|entry| entry["name"] == server["name"]),
                    expected
                );
            }
            row["harness_sync"] = Value::Null;
            store::save(&mut db, &row).await.unwrap();
        })
        .await;
    env.call(Method::DELETE, &format!("/mcp-servers/{id}"), None, 204)
        .await;
}

#[tokio::test]
async fn test_mcp_sse_server_and_workspace_settings() {
    let env = server().await;
    // Spin up a tiny mock MCP HTTP/SSE endpoint on 127.0.0.1:0
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_router = axum::Router::new().route(
        "/sse",
        axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
            let id = body["id"].clone();
            match body["method"].as_str().unwrap_or("") {
                "initialize" => axum::Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {"protocolVersion": "2025-03-26", "capabilities": {"tools": {}}}
                })),
                "tools/list" => axum::Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {"tools": [{"name": "query_metrics"}, {"name": "list_alerts"}]}
                })),
                _ => axum::Json(json!({"jsonrpc": "2.0", "id": id, "result": {}})),
            }
        }),
    );
    env.app
        .scope(async move || {
            laravel::task::spawn(async move {
                let _ = axum::serve(listener, mock_router).await;
            });
        })
        .await;

    let created = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Grafana Mock",
                "transport": "http",
                "endpoint": format!("http://{addr}/sse"),
                "description": "Mock telemetry",
            })),
            201,
        )
        .await;
    assert_eq!(created["confirmed"], true);
    let id = created["id"].as_str().unwrap();
    let probed = env
        .call(Method::POST, &format!("/mcp-servers/{id}/test"), None, 200)
        .await;
    assert_eq!(probed["ok"], true);
    assert_eq!(probed["tools"], json!(["query_metrics", "list_alerts"]));

    // Workspace settings GET/PATCH with If-Match
    let (st, ws, etag) = env
        .call_raw(Method::GET, "/workspace/settings", None, &[])
        .await;
    assert_eq!(st, 200);
    assert_eq!(ws["default_policy"], "accept-edits");
    env.call(
        Method::PATCH,
        "/workspace/settings",
        Some(json!({"default_policy": "full-access"})),
        412,
    )
    .await;
    let (st, updated, _) = env
        .call_raw(
            Method::PATCH,
            "/workspace/settings",
            Some(json!({"default_policy": "full-access", "monthly_spend_limit_usd": 750})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(updated["default_policy"], "full-access");
    assert_eq!(updated["monthly_spend_limit_usd"], 750);
}

// ---------- Review Findings #1–#7 Regression Tests ----------

#[tokio::test]
async fn test_confirmations_bind_to_exact_endpoint_and_skill_hash() {
    let env = server().await;
    // 1a. MCP stdio confirm must reject stale endpoint (409) and stale ETag (412)
    let (st, created, etag1) = env
        .call_raw(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Bound Stdio",
                "transport": "stdio",
                "endpoint": "echo v1",
            })),
            &[],
        )
        .await;
    assert_eq!(st, 201);
    let id = created["id"].as_str().unwrap();

    // Edit endpoint between display and confirm -> version bumps and endpoint changes to "echo v2"
    let (st, _, etag2) = env
        .call_raw(
            Method::PATCH,
            &format!("/mcp-servers/{id}"),
            Some(json!({"endpoint": "echo v2"})),
            &[("If-Match", etag1.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);

    // Confirm without If-Match -> 412 and remains unconfirmed
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/mcp-servers/{id}/confirm"),
            Some(json!({"endpoint": "echo v2"})),
            &[],
        )
        .await;
    assert_eq!(st, 412);

    // Confirm with current ETag but stale endpoint -> 409 and remains unconfirmed
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/mcp-servers/{id}/confirm"),
            Some(json!({"endpoint": "echo v1"})),
            &[("If-Match", etag2.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 409);

    // Confirm with current endpoint but stale ETag -> 412 and remains unconfirmed
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/mcp-servers/{id}/confirm"),
            Some(json!({"endpoint": "echo v2"})),
            &[("If-Match", etag1.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 412);

    let current = env
        .call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
        .await;
    assert_eq!(current["confirmed"], false);

    // Confirm with exact current endpoint + current ETag -> 200
    let (st, confirmed, _) = env
        .call_raw(
            Method::POST,
            &format!("/mcp-servers/{id}/confirm"),
            Some(json!({"endpoint": "echo v2"})),
            &[("If-Match", etag2.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(confirmed["confirmed"], true);

    // 1b. Skill confirm must reject stale hash (409) and NOT approve the newer version
    let v1_dir = write_skill_dir(
        "Runner",
        "v1",
        &[("scripts/run.sh", "#!/bin/sh\necho v1\n")],
    );
    let v1 = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": v1_dir.path()})),
            201,
        )
        .await;
    let h1 = v1["hash"].as_str().unwrap().to_owned();
    let agent_id = env.new_skill_agent(&["runner"]).await;

    // Update skill to v2 before user clicks Confirm
    let v2 = env
        .call(
            Method::PUT,
            "/skills/runner",
            Some(json!({
                "files": {
                    "SKILL.md": "---\nname: Runner\ndescription: v2\n---\n# Runner v2\n",
                    "scripts/run.sh": "#!/bin/sh\necho v2\n",
                }
            })),
            201,
        )
        .await;
    let h2 = v2["hash"].as_str().unwrap().to_owned();
    assert_ne!(h1, h2);

    // Confirming with v1's hash must fail with 409
    env.call(
        Method::POST,
        &format!("/agents/{agent_id}/skills/runner/confirm"),
        Some(json!({"hash": h1})),
        409,
    )
    .await;

    // v2 is still unconfirmed and not delivered
    let listed = env
        .call(
            Method::GET,
            &format!("/agents/{agent_id}/skills"),
            None,
            200,
        )
        .await;
    let item = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slug"] == "runner")
        .unwrap();
    assert_eq!(item["hash"], h2);
    assert_eq!(item["confirmed"], false);
    assert_eq!(item["delivered"], false);

    // Confirming with v2's exact hash succeeds
    let confirmed = env
        .call(
            Method::POST,
            &format!("/agents/{agent_id}/skills/runner/confirm"),
            Some(json!({"hash": h2})),
            200,
        )
        .await;
    assert_eq!(confirmed["confirmed"], true);
    assert_eq!(confirmed["delivered"], true);
}

#[tokio::test]
async fn test_workspace_read_only_enforces_permissions_and_file_writes() {
    let env = server().await;
    // Switch workspace policy to read-only
    let (_, _, etag) = env
        .call_raw(Method::GET, "/workspace/settings", None, &[])
        .await;
    let (st, updated, _) = env
        .call_raw(
            Method::PATCH,
            "/workspace/settings",
            Some(json!({"default_policy": "plan"})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(updated["default_policy"], "plan");

    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "ro"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&[]).await;
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    // Directly test permission::request under workspace read-only policy:
    // - edit / execute tool calls are rejected immediately
    // - read-only inspection tool calls are allowed
    let daemon = env.daemon.clone();
    let agent_val = env
        .call(Method::GET, &format!("/agents/{agent_id}"), None, 200)
        .await;
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "title": "ro-chat", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let chat = crate::chat::Chat {
        kind: crate::chat::Kind::Session,
        data: session,
    };
    let engine = daemon.engines[0].clone();
    let options = json!([
        {"optionId": "allow_once", "kind": "allow_once"},
        {"optionId": "reject_once", "kind": "reject_once"}
    ]);

    let (exec_res, edit_res, read_res) = env
        .app
        .scope(async || {
            let exec = crate::permission::request(
                &daemon,
                &chat,
                &agent_val,
                &engine,
                &json!({
                    "toolCall": {"kind": "execute", "title": "rm -rf /tmp/x", "rawInput": {"command": "echo hi"}},
                    "options": options
                }),
            )
            .await
            .unwrap();
            let edit = crate::permission::request(
                &daemon,
                &chat,
                &agent_val,
                &engine,
                &json!({
                    "toolCall": {"kind": "edit", "title": "edit file", "rawInput": {}},
                    "options": options
                }),
            )
            .await
            .unwrap();
            let read = crate::permission::request(
                &daemon,
                &chat,
                &agent_val,
                &engine,
                &json!({
                    "toolCall": {"kind": "read", "title": "read file", "rawInput": {}},
                    "options": options
                }),
            )
            .await
            .unwrap();
            (exec, edit, read)
        })
        .await;

    assert_eq!(exec_res["outcome"]["optionId"], "reject_once");
    assert_eq!(edit_res["outcome"]["optionId"], "reject_once");
    assert_eq!(read_res["outcome"]["optionId"], "allow_once");
}

#[tokio::test]
async fn test_access_levels_decide_edits_and_commands() {
    let env = server().await;
    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "levels"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;
    let agent_val = env
        .call(Method::GET, &format!("/agents/{agent_id}"), None, 200)
        .await;
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "title": "levels-chat", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let chat = crate::chat::Chat {
        kind: crate::chat::Kind::Session,
        data: session,
    };
    let daemon = env.daemon.clone();
    let engine = daemon.engines[0].clone();
    let options = json!([
        {"optionId": "allow_once", "kind": "allow_once"},
        {"optionId": "reject_once", "kind": "reject_once"}
    ]);
    let exec = json!({"toolCall": {"kind": "execute", "title": "run", "rawInput": {"command": "echo hi"}}, "options": options});
    let edit =
        json!({"toolCall": {"kind": "edit", "title": "edit", "rawInput": {}}, "options": options});
    let push = json!({"toolCall": {"kind": "execute", "title": "run", "rawInput": {"command": "git push origin HEAD:main"}}, "options": options});

    let decide = async |level: &str| {
        let (_, _, etag) = env
            .call_raw(Method::GET, "/workspace/settings", None, &[])
            .await;
        let (st, _, _) = env
            .call_raw(
                Method::PATCH,
                "/workspace/settings",
                Some(json!({"default_policy": level})),
                &[("If-Match", etag.as_deref().unwrap())],
            )
            .await;
        assert_eq!(st, 200);
        let wait = Duration::from_millis(400);
        env.app
            .scope(async || {
                let mut out = Vec::new();
                for params in [&edit, &exec, &push] {
                    let call =
                        crate::permission::request(&daemon, &chat, &agent_val, &engine, params);
                    out.push(match tokio::time::timeout(wait, call).await {
                        Ok(reply) => reply.unwrap()["outcome"]["optionId"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                        Err(_) => "asks".to_owned(),
                    });
                }
                out
            })
            .await
    };
    assert_eq!(
        decide("plan").await,
        ["reject_once", "reject_once", "reject_once"]
    );
    assert_eq!(decide("accept-edits").await, ["allow_once", "asks", "asks"]);
    assert_eq!(
        decide("full-access").await,
        ["allow_once", "allow_once", "asks"]
    );
    decide("accept-edits").await;
}

#[tokio::test]
async fn broker_auto_grants_use_the_once_option() {
    let env = server().await;
    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "once"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;
    let agent_val = env
        .call(Method::GET, &format!("/agents/{agent_id}"), None, 200)
        .await;
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "title": "once-chat", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let chat = crate::chat::Chat {
        kind: crate::chat::Kind::Session,
        data: session,
    };
    let daemon = env.daemon.clone();
    let engine = daemon.engines[0].clone();
    let params = json!({
        "toolCall": {"kind": "execute", "title": "run", "rawInput": {"command": "echo hi"}},
        "options": [
            {"optionId": "allow_always", "kind": "allow_always"},
            {"optionId": "allow_once", "kind": "allow_once"},
            {"optionId": "reject_once", "kind": "reject_once"}
        ]
    });
    let set_level = async |level: &str| {
        let (_, _, etag) = env
            .call_raw(Method::GET, "/workspace/settings", None, &[])
            .await;
        let (st, _, _) = env
            .call_raw(
                Method::PATCH,
                "/workspace/settings",
                Some(json!({"default_policy": level})),
                &[("If-Match", etag.as_deref().unwrap())],
            )
            .await;
        assert_eq!(st, 200);
    };
    set_level("full-access").await;
    let reply = env
        .app
        .scope(async || {
            crate::permission::request(&daemon, &chat, &agent_val, &engine, &params)
                .await
                .unwrap()
        })
        .await;
    set_level("accept-edits").await;
    assert_eq!(reply["outcome"]["optionId"], "allow_once");
}

#[tokio::test]
async fn test_routine_dispatches_through_f1_goal_driver() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [[
            {"mcp": "issue_report", "args": {"status": "done", "summary": "Routine completed"}},
            {"text": "All checks healthy."}
        ]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("routine.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }

    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "ops"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&[]).await;
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/routines"),
        Some(json!({
            "agent_id": agent_id,
            "title": "Hourly health",
            "brief": "Inspect service health",
            "cron": "15 3 * * *",
        })),
        201,
    )
    .await;

    let matching = Utc.with_ymd_and_hms(2026, 12, 7, 3, 15, 0).unwrap();
    env.app
        .scope(async || {
            routines::fire_routines(&env.daemon, matching)
                .await
                .unwrap()
        })
        .await;

    // Wait for F1 driver to dispatch and finish the run with wake_reason = "schedule"
    let mut found_run = None;
    for _ in 0..100 {
        let runs = env
            .call(
                Method::GET,
                &format!("/runs?agent_id={agent_id}"),
                None,
                200,
            )
            .await;
        if let Some(run) = runs["items"]
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["state"] == "ended"))
        {
            found_run = Some(run.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let run = found_run.expect("routine goal was not dispatched and completed by F1 driver");
    assert_eq!(run["wake_reason"], "schedule");
    assert!(run["issue_id"].as_str().is_some());

    // Exactly one session/new prompt was delivered to the fake engine
    let log = fs::read_to_string(&log_path).unwrap_or_default();
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        1,
        "expected exactly 1 engine session, got {log}"
    );
}

#[tokio::test]
async fn test_mcp_http_and_legacy_sse_lifecycle_and_acp_capabilities() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "ok"}]],
        "SseBot": [[{"text": "ok"}]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("cap.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }

    // 1. Strict Streamable HTTP MCP server: rejects tools/list unless notifications/initialized arrived first!
    let http_initialized = Arc::new(AtomicBool::new(false));
    let http_flag = http_initialized.clone();
    let http_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let http_addr = http_listener.local_addr().unwrap();
    let http_router = axum::Router::new().route(
        "/mcp",
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
            let flag = http_flag.clone();
            async move {
                let id = body["id"].clone();
                match body["method"].as_str().unwrap_or("") {
                    "initialize" => axum::Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"protocolVersion": "2025-03-26", "capabilities": {"tools": {}}}
                    })),
                    "notifications/initialized" => {
                        flag.store(true, Ordering::SeqCst);
                        axum::Json(json!({}))
                    }
                    "tools/list" => {
                        if !flag.load(Ordering::SeqCst) {
                            axum::Json(json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": {"code": -32002, "message": "notifications/initialized required"}
                            }))
                        } else {
                            axum::Json(json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {"tools": [{"name": "http_tool_a"}]}
                            }))
                        }
                    }
                    _ => axum::Json(json!({"jsonrpc": "2.0", "id": id, "result": {}})),
                }
            }
        }),
    );
    env.app
        .scope(async move || {
            laravel::task::spawn(async move {
                let _ = axum::serve(http_listener, http_router).await;
            });
        })
        .await;

    // 2. Strict Legacy HTTP+SSE MCP server:
    // GET /sse streams `event: endpoint\ndata: /messages\n\n` and then forwards JSON-RPC replies over SSE.
    // POST /messages requires initialize -> notifications/initialized -> tools/list.
    let sse_initialized = Arc::new(AtomicBool::new(false));
    let (sse_tx, _) = tokio::sync::broadcast::channel::<String>(16);
    let sse_tx_srv = sse_tx.clone();
    let sse_flag = sse_initialized.clone();
    let sse_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let sse_addr = sse_listener.local_addr().unwrap();
    env.app
        .scope(async move || {
            laravel::task::spawn(async move {
                use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
                while let Ok((stream, _)) = sse_listener.accept().await {
                    let tx = sse_tx_srv.clone();
                    let flag = sse_flag.clone();
                    laravel::task::spawn(async move {
                        let (rd, mut wr) = stream.into_split();
                        let mut reader = BufReader::new(rd);
                        let mut req_line = String::new();
                        if reader.read_line(&mut req_line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let mut content_len = 0usize;
                        loop {
                            let mut h = String::new();
                            if reader.read_line(&mut h).await.unwrap_or(0) == 0 {
                                break;
                            }
                            let trimmed = h.trim();
                            if trimmed.is_empty() {
                                break;
                            }
                            if let Some((k, v)) = trimmed.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        if req_line.starts_with("GET /sse ") {
                            let mut rx = tx.subscribe();
                            let _ = wr
                                .write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nevent: endpoint\ndata: /messages\n\n",
                                )
                                .await;
                            let _ = wr.flush().await;
                            while let Ok(msg) = rx.recv().await {
                                if wr.write_all(msg.as_bytes()).await.is_err() {
                                    break;
                                }
                                let _ = wr.flush().await;
                            }
                        } else if req_line.starts_with("POST /messages ") {
                            let mut body_buf = vec![0u8; content_len];
                            let _ = reader.read_exact(&mut body_buf).await;
                            if let Ok(body) = serde_json::from_slice::<Value>(&body_buf) {
                                let id = body["id"].clone();
                                match body["method"].as_str().unwrap_or("") {
                                    "initialize" => {
                                        let msg = json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "result": {"protocolVersion": "2024-11-05", "capabilities": {"tools": {}}}
                                        });
                                        let _ = tx.send(format!("event: message\ndata: {msg}\n\n"));
                                    }
                                    "notifications/initialized" => {
                                        flag.store(true, Ordering::SeqCst);
                                    }
                                    "tools/list" => {
                                        let msg = if !flag.load(Ordering::SeqCst) {
                                            json!({
                                                "jsonrpc": "2.0",
                                                "id": id,
                                                "error": {"code": -32002, "message": "notifications/initialized required"}
                                            })
                                        } else {
                                            json!({
                                                "jsonrpc": "2.0",
                                                "id": id,
                                                "result": {"tools": [{"name": "sse_tool_b"}]}
                                            })
                                        };
                                        let _ = tx.send(format!("event: message\ndata: {msg}\n\n"));
                                    }
                                    _ => {}
                                }
                            }
                            let _ = wr
                                .write_all(b"HTTP/1.1 202 Accepted\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                                .await;
                            let _ = wr.flush().await;
                        }
                    });
                }
            });
        })
        .await;

    // Register & test both servers
    let http_srv = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Streamable Server",
                "transport": "http",
                "endpoint": format!("http://{http_addr}/mcp"),
            })),
            201,
        )
        .await;
    let sse_srv = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Legacy SSE Server",
                "transport": "sse",
                "endpoint": format!("http://{sse_addr}/sse"),
            })),
            201,
        )
        .await;

    let http_probe = env
        .call(
            Method::POST,
            &format!("/mcp-servers/{}/test", http_srv["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(http_probe["ok"], true);
    assert_eq!(http_probe["tools"], json!(["http_tool_a"]));
    assert!(http_initialized.load(Ordering::SeqCst));

    let sse_probe = env
        .call(
            Method::POST,
            &format!("/mcp-servers/{}/test", sse_srv["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(sse_probe["ok"], true);
    assert_eq!(sse_probe["tools"], json!(["sse_tool_b"]));
    assert!(sse_initialized.load(Ordering::SeqCst));

    // Verify ACP capability-matched delivery:
    // - full engine (http+sse) receives Streamable Server as type=http and Legacy SSE Server as type=sse
    // - sse_only engine receives ONLY Legacy SSE Server (type=sse), NOT Streamable Server (type=http)
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "caps"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let full_agent = env.new_skill_agent(&[]).await;
    let sse_agent_val = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "SseBot",
                "role": "ops",
                "engine_id": "eng_sse_only",
                "skills": [],
            })),
            201,
        )
        .await;
    let sse_agent = sse_agent_val["id"].as_str().unwrap().to_owned();
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [full_agent, sse_agent]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    env.skill_turn(&full_agent, space_id).await;
    let log1 = fs::read_to_string(&log_path).unwrap();
    let frame1: Value = serde_json::from_str(log1.lines().last().unwrap()).unwrap();
    let servers1 = frame1["mcpServers"].as_array().unwrap();
    assert!(servers1.iter().any(|s| s["name"] == "Streamable Server"
        && s["type"] == "http"
        && s["url"].as_str().unwrap().contains("/mcp/s/")));
    assert!(servers1.iter().any(|s| s["name"] == "Legacy SSE Server"
        && s["type"] == "http"
        && s["url"].as_str().unwrap().contains("/mcp/s/")));
    assert!(
        !frame1["mcpServers"]
            .to_string()
            .contains(&http_addr.to_string())
    );

    env.skill_turn(&sse_agent, space_id).await;
    let log2 = fs::read_to_string(&log_path).unwrap();
    let frame2: Value = serde_json::from_str(log2.lines().last().unwrap()).unwrap();
    let servers2 = frame2["mcpServers"].as_array().unwrap();
    assert!(!servers2.iter().any(|s| s["name"] == "legos"));
    let stdio = servers2
        .iter()
        .find(|s| s["name"] == "Legacy SSE Server")
        .unwrap();
    assert_eq!(stdio["type"], "stdio");
    assert!(Path::new(stdio["command"].as_str().unwrap()).is_absolute());
    assert_eq!(stdio["args"][0], "mcp-proxy");
}

#[tokio::test]
async fn g13_runtime_skill_directories_negotiated_before_send_or_record() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "ok"}]],
        "NoSkillBot": [[{"text": "ok"}]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("skills_cap.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }

    let note_dir = write_skill_dir("Guide", "g", &[]);
    let note = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": note_dir.path()})),
            201,
        )
        .await;
    let hash = note["hash"].as_str().unwrap();

    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "sc"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let supported_agent = env.new_skill_agent(&["guide"]).await;
    let unsupported_val = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "NoSkillBot",
                "role": "ops",
                "engine_id": "eng_noskills",
                "skills": ["guide"],
            })),
            201,
        )
        .await;
    let unsupported_agent = unsupported_val["id"].as_str().unwrap().to_owned();
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [supported_agent, unsupported_agent]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    // Supported engine: receives additionalDirectories and records delivered skill on run
    env.skill_turn(&supported_agent, space_id).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let frame1: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(
        found_skills(&frame1)
            .first()
            .is_some_and(|(name, _)| name == "guide")
    );
    let runs1 = env.runs_of(&supported_agent, 1).await;
    assert!(runs1[0]["skills"].to_string().contains(hash));

    // What an engine does to its skills stays in its own copy
    let version = env.data.join("skills/guide").join(hash).join("SKILL.md");
    let text = fs::read_to_string(&version).unwrap();
    let _spoil = set_fake_script(
        json!({"Kai": [[{"spoil_skills": true}, {"skills": true}, {"text": " ok"}]], "NoSkillBot": [[{"text": "ok"}]]}),
    );
    env.skill_turn(&supported_agent, space_id).await;
    let told = json!(events(&env, "message.completed").await).to_string();
    assert!(told.contains("skill guide: spoiled"));
    assert_eq!(fs::read_to_string(&version).unwrap(), text);

    // Unsupported engine: does NOT receive additionalDirectories and records empty skills on run
    env.skill_turn(&unsupported_agent, space_id).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let frame2: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(
        frame2.get("additionalDirectories").is_none()
            || frame2["additionalDirectories"]
                .as_array()
                .is_some_and(|a| a.is_empty()),
        "unsupported engine should not receive additionalDirectories: {frame2}"
    );
    let runs2 = env.runs_of(&unsupported_agent, 1).await;
    assert_eq!(runs2[0]["skills"], json!([]));
    let unsupported = env
        .call(
            Method::GET,
            &format!("/agents/{unsupported_agent}/capabilities?chat_kind=session"),
            None,
            200,
        )
        .await;
    let guide = unsupported["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "Guide")
        .unwrap();
    assert_eq!(guide["delivery"], "omitted");
    assert_eq!(
        guide["reason"],
        "This harness needs an explicit skill install"
    );

    // POST /engines/{id}/test must also report delivered: false when engine lacks additionalDirectories
    let probe_unsupported = env
        .call(
            Method::POST,
            "/engines/eng_noskills/test",
            Some(json!({"agent_id": unsupported_agent})),
            200,
        )
        .await;
    let listed_skills = probe_unsupported["skills"].as_array().unwrap();
    assert_eq!(listed_skills.len(), 1);
    assert_eq!(listed_skills[0]["slug"], "guide");
    assert_eq!(listed_skills[0]["delivered"], false);
    assert_eq!(listed_skills[0]["listed"], false);
}

#[tokio::test]
async fn test_mcp_pause_edit_delete_apply_to_subsequent_turns_in_same_chat() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "t1"}], [{"text": "t2"}], [{"text": "t3"}], [{"text": "t4"}]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("mcp_reuse.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }

    let (st, srv, etag1) = env
        .call_raw(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "Dynamic MCP",
                "transport": "http",
                "endpoint": "http://127.0.0.1:19991/mcp",
            })),
            &[],
        )
        .await;
    assert_eq!(st, 201);
    let srv_id = srv["id"].as_str().unwrap();

    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "reuse"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&[]).await;
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "title": "persistent", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let ses_id = session["id"].as_str().unwrap();

    async fn send_and_wait(
        env: &Env,
        ses_id: &str,
        agent_id: &str,
        text: &str,
        expected_msgs: usize,
    ) {
        let key = store::id("idem");
        let (st, val, _) = env
            .call_raw(
                Method::POST,
                &format!("/sessions/{ses_id}/messages"),
                Some(json!({"text": text})),
                &[("Idempotency-Key", &key)],
            )
            .await;
        assert_eq!(st, 202, "send_and_wait failed: {val}");
        for _ in 0..80 {
            let msgs = env
                .call(
                    Method::GET,
                    &format!("/sessions/{ses_id}/messages"),
                    None,
                    200,
                )
                .await;
            let done = msgs["items"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                        .count()
                })
                .unwrap_or(0);
            if done >= expected_msgs && env.daemon.turns.status(agent_id) == "idle" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("turn {expected_msgs} did not finish");
    }

    // Turn 1: server enabled -> present
    send_and_wait(&env, ses_id, &agent_id, "turn 1", 1).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f1: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(f1["mcpServers"].to_string().contains("Dynamic MCP"));
    assert!(!f1["mcpServers"].to_string().contains("127.0.0.1:19991"));

    // Pause server -> Turn 2 in SAME session must NOT include it
    let (st, _, etag2) = env
        .call_raw(
            Method::PATCH,
            &format!("/mcp-servers/{srv_id}"),
            Some(json!({"enabled": false})),
            &[("If-Match", etag1.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    send_and_wait(&env, ses_id, &agent_id, "turn 2", 2).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f2: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(!f2["mcpServers"].to_string().contains("Dynamic MCP"));

    // Resume + edit endpoint -> Turn 3 in SAME session sees updated endpoint
    let (st, _, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/mcp-servers/{srv_id}"),
            Some(json!({"enabled": true, "endpoint": "http://127.0.0.1:19992/mcp"})),
            &[("If-Match", etag2.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    send_and_wait(&env, ses_id, &agent_id, "turn 3", 3).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f3: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(f3["mcpServers"].to_string().contains("Dynamic MCP"));
    assert!(!f3["mcpServers"].to_string().contains("127.0.0.1:1999"));

    // Delete server -> Turn 4 in SAME session does NOT include it
    env.call(Method::DELETE, &format!("/mcp-servers/{srv_id}"), None, 204)
        .await;
    send_and_wait(&env, ses_id, &agent_id, "turn 4", 4).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f4: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(!f4["mcpServers"].to_string().contains("Dynamic MCP"));
}

#[tokio::test]
async fn test_unified_runs_include_chat_goal_issue_and_skill_studio() {
    let env = server().await;
    let script = set_fake_script(json!({
        "Kai": [
            [{"text": "ok"}],
            [
                {"mcp": "issue_report", "args": {"status": "done", "summary": "done"}},
                {"text": "goal reply"}
            ],
            [{"text": "studio reply"}]
        ]
    }));

    let session_log = script.path().join("session-new");
    let prompt_log = script.path().join("prompts");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &session_log);
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }

    let note_dir = write_skill_dir("Guide", "g", &[]);
    let note = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": note_dir.path()})),
            201,
        )
        .await;
    let hash = note["hash"].as_str().unwrap().to_owned();

    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "uni"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&["guide"]).await;
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    // 1. Chat turn
    env.skill_turn(&agent_id, space_id).await;

    // 2. Goal-issue run via routine -> F1 driver
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/routines"),
        Some(json!({
            "agent_id": agent_id,
            "title": "Check",
            "brief": "Run check",
            "cron": "0 4 * * *",
        })),
        201,
    )
    .await;
    let at = Utc.with_ymd_and_hms(2026, 12, 7, 4, 0, 0).unwrap();
    env.app
        .scope(async || routines::fire_routines(&env.daemon, at).await.unwrap())
        .await;
    for _ in 0..100 {
        let runs = env
            .call(
                Method::GET,
                &format!("/runs?agent_id={agent_id}"),
                None,
                200,
            )
            .await;
        if runs["items"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|r| r["wake_reason"] == "schedule" && r["state"] == "ended")
        }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let cwd_log = fs::read_to_string(session_log).unwrap();
    let issue_session: Value = serde_json::from_str(cwd_log.lines().last().unwrap()).unwrap();
    let identity_root = env.data.join("agents");
    assert!(
        !issue_session
            .to_string()
            .contains(identity_root.to_str().unwrap())
    );
    let prompts = fs::read_to_string(prompt_log).unwrap();
    let issue_prompt: Value = serde_json::from_str(prompts.lines().last().unwrap()).unwrap();
    let issue_text = store::field(&issue_prompt["prompt"][0], "text");
    assert!(
        issue_text.contains("Run check")
            && issue_text.contains("SOUL.md")
            && issue_text.contains("AGENTS.md"),
        "{issue_text}"
    );

    // 3. Skill Studio test run
    env.call(
        Method::POST,
        "/skills/guide/test",
        Some(json!({"agent_id": agent_id, "text": "test", "hash": hash})),
        200,
    )
    .await;

    // GET /runs must contain all 3 runs in one unified store, each with delivered skills!
    let runs = env.runs_of(&agent_id, 3).await;
    assert_eq!(runs.len(), 3, "expected 3 unified runs, got {runs:?}");
    let reasons: Vec<&str> = runs
        .iter()
        .filter_map(|r| r["wake_reason"].as_str())
        .collect();
    assert!(reasons.contains(&"chat"), "missing chat run: {reasons:?}");
    assert!(
        reasons.contains(&"schedule"),
        "missing goal-issue run: {reasons:?}"
    );
    assert!(
        reasons.contains(&"skill_test"),
        "missing skill_test run: {reasons:?}"
    );
    for r in &runs {
        assert!(
            r["skills"].to_string().contains(&hash),
            "run missing delivered skill version {hash}: {r}"
        );
        assert_eq!(
            r["engine"], "eng_fake",
            "expected unified engine.id() on run: {r}"
        );
    }
}

#[tokio::test]
async fn test_skill_disable_and_unassign_invalidate_warm_idle_peers() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "t1"}], [{"text": "t2"}], [{"text": "t3"}], [{"text": "t4"}]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let log_path = log_dir.path().join("skill_invalidation.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_NEW_LOG", &log_path);
    }

    let note_dir = write_skill_dir("Guide", "g", &[]);
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": note_dir.path()})),
        201,
    )
    .await;

    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "sk-inv"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&["guide"]).await;
    let (_, _, sp_etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", sp_etag.as_deref().unwrap())],
    )
    .await;

    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "title": "warm-skills", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let ses_id = session["id"].as_str().unwrap();

    async fn send_and_wait(
        env: &Env,
        ses_id: &str,
        agent_id: &str,
        text: &str,
        expected_msgs: usize,
    ) {
        let key = store::id("idem");
        let (st, val, _) = env
            .call_raw(
                Method::POST,
                &format!("/sessions/{ses_id}/messages"),
                Some(json!({"text": text})),
                &[("Idempotency-Key", &key)],
            )
            .await;
        assert_eq!(st, 202, "send_and_wait failed: {val}");
        for _ in 0..80 {
            let msgs = env
                .call(
                    Method::GET,
                    &format!("/sessions/{ses_id}/messages"),
                    None,
                    200,
                )
                .await;
            let done = msgs["items"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                        .count()
                })
                .unwrap_or(0);
            if done >= expected_msgs && env.daemon.turns.status(agent_id) == "idle" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("turn {expected_msgs} did not finish");
    }

    // Turn 1: skill enabled and assigned -> delivered
    send_and_wait(&env, ses_id, &agent_id, "turn 1", 1).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f1: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(
        found_skills(&f1)
            .first()
            .is_some_and(|(name, _)| name == "guide"),
        "turn 1 should deliver guide skill: {f1}"
    );

    // Disable skill -> warm idle peer must be invalidated for turn 2 in SAME session
    env.call(
        Method::PATCH,
        "/skills/guide",
        Some(json!({"enabled": false})),
        200,
    )
    .await;
    send_and_wait(&env, ses_id, &agent_id, "turn 2", 2).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f2: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(
        found_skills(&f2).is_empty(),
        "turn 2 must not deliver disabled skill: {f2}"
    );

    // Re-enable skill -> warm idle peer must be invalidated for turn 3
    env.call(
        Method::PATCH,
        "/skills/guide",
        Some(json!({"enabled": true})),
        200,
    )
    .await;
    send_and_wait(&env, ses_id, &agent_id, "turn 3", 3).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f3: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(
        found_skills(&f3)
            .first()
            .is_some_and(|(name, _)| name == "guide"),
        "turn 3 should deliver re-enabled skill: {f3}"
    );

    // Unassign skill via PATCH /agents/{id} -> warm idle peer must be invalidated for turn 4
    let (_, _, ag_etag) = env
        .call_raw(Method::GET, &format!("/agents/{agent_id}"), None, &[])
        .await;
    let (st, _, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/agents/{agent_id}"),
            Some(json!({"skills": []})),
            &[("If-Match", ag_etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    send_and_wait(&env, ses_id, &agent_id, "turn 4", 4).await;
    let log = fs::read_to_string(&log_path).unwrap();
    let f4: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert!(
        found_skills(&f4).is_empty(),
        "turn 4 must not deliver unassigned skill: {f4}"
    );
}

#[tokio::test]
async fn test_mcp_legacy_sse_json_ack_and_direct_rpc_error() {
    let env = server().await;

    // Part A: Legacy SSE server that replies 202 Accepted with {"status":"accepted"} on POST
    // and streams the actual JSON-RPC replies over SSE.
    let (ack_tx, _) = tokio::sync::broadcast::channel::<String>(16);
    let ack_tx_srv = ack_tx.clone();
    let ack_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let ack_addr = ack_listener.local_addr().unwrap();
    env.app
        .scope(async move || {
            laravel::task::spawn(async move {
                use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
                while let Ok((stream, _)) = ack_listener.accept().await {
                    let tx = ack_tx_srv.clone();
                    laravel::task::spawn(async move {
                        let (rd, mut wr) = stream.into_split();
                        let mut reader = BufReader::new(rd);
                        let mut req_line = String::new();
                        if reader.read_line(&mut req_line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let mut content_len = 0usize;
                        loop {
                            let mut h = String::new();
                            if reader.read_line(&mut h).await.unwrap_or(0) == 0 {
                                break;
                            }
                            let trimmed = h.trim();
                            if trimmed.is_empty() {
                                break;
                            }
                            if let Some((k, v)) = trimmed.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        if req_line.starts_with("GET /sse ") {
                            let mut rx = tx.subscribe();
                            let _ = wr
                                .write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nevent: endpoint\ndata: /messages\n\n",
                                )
                                .await;
                            let _ = wr.flush().await;
                            while let Ok(msg) = rx.recv().await {
                                if wr.write_all(msg.as_bytes()).await.is_err() {
                                    break;
                                }
                                let _ = wr.flush().await;
                            }
                        } else if req_line.starts_with("POST /messages ") {
                            let mut body_buf = vec![0u8; content_len];
                            let _ = reader.read_exact(&mut body_buf).await;
                            if let Ok(body) = serde_json::from_slice::<Value>(&body_buf) {
                                let id = body["id"].clone();
                                match body["method"].as_str().unwrap_or("") {
                                    "initialize" => {
                                        let msg = json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "result": {"protocolVersion": "2024-11-05", "capabilities": {"tools": {}}}
                                        });
                                        let _ = tx.send(format!("event: message\ndata: {msg}\n\n"));
                                    }
                                    "tools/list" => {
                                        let msg = json!({
                                            "jsonrpc": "2.0",
                                            "id": id,
                                            "result": {"tools": [{"name": "ack_sse_tool"}]}
                                        });
                                        let _ = tx.send(format!("event: message\ndata: {msg}\n\n"));
                                    }
                                    _ => {}
                                }
                            }
                            let ack = r#"{"status":"accepted"}"#;
                            let resp = format!(
                                "HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                                ack.len(),
                                ack
                            );
                            let _ = wr.write_all(resp.as_bytes()).await;
                            let _ = wr.flush().await;
                        }
                    });
                }
            });
        })
        .await;

    let ack_srv = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "SSE JSON Ack",
                "transport": "sse",
                "endpoint": format!("http://{ack_addr}/sse"),
            })),
            201,
        )
        .await;
    let ack_probe = env
        .call(
            Method::POST,
            &format!("/mcp-servers/{}/test", ack_srv["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(ack_probe["ok"], true, "ack_probe = {ack_probe}");
    assert_eq!(ack_probe["tools"], json!(["ack_sse_tool"]));

    // Part B: Legacy SSE server that returns a direct JSON-RPC error on POST /messages
    // without sending anything on the SSE stream -> must fail immediately with that error.
    let err_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let err_addr = err_listener.local_addr().unwrap();
    env.app
        .scope(async move || {
            laravel::task::spawn(async move {
                use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
                while let Ok((stream, _)) = err_listener.accept().await {
                    laravel::task::spawn(async move {
                        let (rd, mut wr) = stream.into_split();
                        let mut reader = BufReader::new(rd);
                        let mut req_line = String::new();
                        if reader.read_line(&mut req_line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let mut content_len = 0usize;
                        loop {
                            let mut h = String::new();
                            if reader.read_line(&mut h).await.unwrap_or(0) == 0 {
                                break;
                            }
                            let trimmed = h.trim();
                            if trimmed.is_empty() {
                                break;
                            }
                            if let Some((k, v)) = trimmed.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        if req_line.starts_with("GET /sse ") {
                            let _ = wr
                                .write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nevent: endpoint\ndata: /messages\n\n",
                                )
                                .await;
                            let _ = wr.flush().await;
                            // Keep stream open without sending RPC responses
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        } else if req_line.starts_with("POST /messages ") {
                            let mut body_buf = vec![0u8; content_len];
                            let _ = reader.read_exact(&mut body_buf).await;
                            let body: Value =
                                serde_json::from_slice(&body_buf).unwrap_or_default();
                            let id = body["id"].clone();
                            let payload = match body["method"].as_str().unwrap_or("") {
                                "initialize" => json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {"protocolVersion": "2024-11-05", "capabilities": {}}
                                })
                                .to_string(),
                                "tools/list" => json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "error": {"code": -32601, "message": "tools disabled"}
                                })
                                .to_string(),
                                _ => String::new(),
                            };
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                                payload.len(),
                                payload
                            );
                            let _ = wr.write_all(resp.as_bytes()).await;
                            let _ = wr.flush().await;
                        }
                    });
                }
            });
        })
        .await;

    let err_srv = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": "SSE Direct Error",
                "transport": "sse",
                "endpoint": format!("http://{err_addr}/sse"),
            })),
            201,
        )
        .await;
    let started = std::time::Instant::now();
    let err_probe = env
        .call(
            Method::POST,
            &format!("/mcp-servers/{}/test", err_srv["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "direct JSON-RPC error should not wait for SSE timeout: {:?}",
        started.elapsed()
    );
    assert_eq!(err_probe["ok"], false, "err_probe = {err_probe}");
    assert!(
        err_probe["error"]
            .as_str()
            .unwrap_or("")
            .contains("tools disabled"),
        "expected direct JSON-RPC error message, got: {err_probe}"
    );
}

// ---------- F7: Org chart and A2A packets ----------

/// The skills that the fake engine found when its session started, by name, each with its text.
fn found_skills(frame: &Value) -> Vec<(String, String)> {
    let found = frame["foundSkills"].as_object();
    let text = |text: &Value| text.as_str().unwrap_or_default().to_owned();
    found
        .into_iter()
        .flatten()
        .map(|(name, found)| (name.clone(), text(found)))
        .collect()
}

/// The events of these kinds, oldest first.
async fn events(env: &Env, like: &str) -> Vec<(String, String, Value)> {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let rows: Vec<(String, String, String)> =
                sqlx::query_as("SELECT topic,type,data FROM events WHERE type LIKE ? ORDER BY seq")
                    .bind(like)
                    .fetch_all(&mut *db)
                    .await
                    .unwrap();
            rows.into_iter()
                .map(|(topic, kind, data)| (topic, kind, serde_json::from_str(&data).unwrap()))
                .collect()
        })
        .await
}

async fn security_cases(
    env: &Env,
) -> Inject<application::security::Security<crate::security::Wired>> {
    env.app.resolve().await
}

async fn wait_for<F, Fut>(mut check: F, label: &str)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    // 30 s: CI runners under full-suite load can exceed 10 s for multi-process chains.
    for _ in 0..600 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {label}");
}

#[tokio::test]
async fn f7_org_chart_reports_to_tree_and_cycle_rejection() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Org Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();

    // 3-level tree: human <- Rhea <- Kai <- Tess
    let rhea = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "Rhea",
                "role": "lead",
                "title": "Engineering Lead",
                "reports_to": "human",
                "engine_id": "eng_fake",
                "space_ids": [space_id],
            })),
            201,
        )
        .await;
    let rhea_id = rhea["id"].as_str().unwrap();
    assert_eq!(rhea["title"], "Engineering Lead");
    assert_eq!(rhea["reports_to"], "human");

    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "Kai",
                "role": "builder",
                "title": "Senior Builder",
                "reports_to": rhea_id,
                "engine_id": "eng_fake",
                "space_ids": [space_id],
            })),
            201,
        )
        .await;
    let kai_id = kai["id"].as_str().unwrap();

    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "Tess",
                "role": "tester",
                "title": "QA Engineer",
                "reports_to": kai_id,
                "engine_id": "eng_fake",
                "space_ids": [space_id],
            })),
            201,
        )
        .await;
    let tess_id = tess["id"].as_str().unwrap();

    // Unknown manager rejected with 422 validation_failed.
    let (status, err, _) = env
        .call_raw(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "Ghost",
                "role": "builder",
                "reports_to": "agt_does_not_exist",
                "engine_id": "eng_fake",
                "space_ids": [space_id],
            })),
            &[],
        )
        .await;
    assert_eq!(status, 422, "unknown manager err = {err}");
    assert_eq!(err["code"], "validation_failed");

    // Self-report rejected with 422 validation_failed.
    let (_, _, rhea_etag) = env
        .call_raw(Method::GET, &format!("/agents/{rhea_id}"), None, &[])
        .await;
    let rhea_etag = rhea_etag.unwrap();
    let (status, err, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/agents/{rhea_id}"),
            Some(json!({"reports_to": rhea_id})),
            &[("if-match", &rhea_etag)],
        )
        .await;
    assert_eq!(status, 422, "self report err = {err}");
    assert_eq!(err["code"], "validation_failed");

    // 2-node cycle rejected with 422 validation_failed.
    let (status, err, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/agents/{rhea_id}"),
            Some(json!({"reports_to": kai_id})),
            &[("if-match", &rhea_etag)],
        )
        .await;
    assert_eq!(status, 422, "2-node cycle err = {err}");
    assert_eq!(err["code"], "validation_failed");

    // 3-node cycle rejected with 422 validation_failed.
    let (status, err, _) = env
        .call_raw(
            Method::PATCH,
            &format!("/agents/{rhea_id}"),
            Some(json!({"reports_to": tess_id})),
            &[("if-match", &rhea_etag)],
        )
        .await;
    assert_eq!(status, 422, "3-node cycle err = {err}");
    assert_eq!(err["code"], "validation_failed");

    // Deleting Kai re-parents Tess to Rhea.
    env.call(
        Method::POST,
        &format!("/agents/{kai_id}/archive"),
        None,
        200,
    )
    .await;
    env.call(
        Method::DELETE,
        &format!("/agents/{kai_id}?confirm=true"),
        None,
        204,
    )
    .await;
    let tess_after = env
        .call(Method::GET, &format!("/agents/{tess_id}"), None, 200)
        .await;
    assert_eq!(tess_after["reports_to"], rhea_id);
}

#[tokio::test]
async fn f7_delegation_rules_and_sub_issue_resume() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Kai": [
            [{"mcp": "issue_create", "args": {"title": "Test the handler", "brief": "run tests", "assignee": "Tess"}}],
            [{"mcp": "issue_report", "args": {"status": "done", "summary": "built and tested"}}],
        ],
        "Tess": [
            [{"mcp": "issue_report", "args": {"status": "done", "summary": "tests pass"}}],
        ],
    }));
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Delegation Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let other_space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Other Space"})),
            201,
        )
        .await;
    let other_space_id = other_space["id"].as_str().unwrap();

    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Kai", "role": "lead", "title": "Lead", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Tess", "role": "tester", "title": "Tester", "reports_to": kai["id"], "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let _out = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Out", "role": "tester", "engine_id": "eng_fake", "space_ids": [other_space_id]})),
            201,
        )
        .await;
    let _picky = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Picky", "role": "tester", "can_receive": false, "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;

    let kai_id = kai["id"].as_str().unwrap();
    let tess_id = tess["id"].as_str().unwrap();

    // Seed a running goal proposed by Kai with one top-level issue for Kai.
    let goal_id = store::id("gol");
    let builder_issue_id = store::id("iss");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let goal = json!({
                "id": goal_id,
                "space_id": space_id,
                "session_id": null,
                "title": "Build and test",
                "type": "research",
                "status": "running",
                "phase": "working",
                "proposed_by": kai_id,
                "origin": null,
                "limits": {"minutes": 30, "tokens": 80000},
                "used": {"minutes": 0, "tokens": 0},
                "outcome": null,
                "candidate": null,
                "delivery": null,
                "fix_rounds": 0,
                "reason": null,
                "started_at": store::now(),
                "closed_at": null,
                "created_at": store::now(),
            });
            store::add(&mut db, "goal", space_id, &goal).await.unwrap();
            let issue = json!({
                "id": builder_issue_id,
                "goal_id": goal_id,
                "space_id": space_id,
                "key": "build",
                "agent_id": kai_id,
                "kind": "read",
                "source_id": null,
                "title": "Build handler",
                "brief": "Delegate test to Tess",
                "n": 0,
                "parent_id": null,
                "escalates": null,
                "worktree_id": null,
                "status": "todo",
                "run_id": null,
                "reason": null,
                "attempt": 0,
                "report": null,
                "review_notes": [],
                "blocked_by": [],
            });
            store::add(&mut db, "issue", &goal_id, &issue)
                .await
                .unwrap();
        })
        .await;

    env.app
        .scope(async || {
            crate::goal::spawn(env.daemon.clone(), goal_id.clone());
        })
        .await;

    wait_for(
        || async {
            let g = env
                .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
                .await;
            g["status"] == "review"
        },
        "delegation goal to reach review",
    )
    .await;

    let goal = env
        .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
        .await;
    let issues = goal["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 2, "issues = {issues:?}");
    let child = &issues[1];
    assert_eq!(child["parent_id"], builder_issue_id);
    assert_eq!(child["agent_id"], tess_id);
    assert_eq!(child["status"], "done");

    // Verify builder runs have wake block: assigned -> unblocked with sub_issues and parent_chain.
    let runs = env
        .call(
            Method::GET,
            &format!("/issues/{builder_issue_id}/runs"),
            None,
            200,
        )
        .await;
    let runs = runs["items"].as_array().unwrap();
    assert_eq!(runs.len(), 2, "builder runs = {runs:?}");
    assert_eq!(runs[0]["wake"]["reason"], "assigned");
    assert_eq!(runs[1]["wake"]["reason"], "unblocked");
    assert_eq!(runs[1]["wake"]["parent_chain"].as_array().unwrap().len(), 2);
    let subs = runs[1]["wake"]["sub_issues"].as_array().unwrap();
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0]["status"], "done");
    assert_eq!(subs[0]["summary"], "tests pass");

    // Verify sub-issue run has 3-element parent_chain and the DELEGATE packet in its wake block.
    let child_id = child["id"].as_str().unwrap();
    let child_runs = env
        .call(Method::GET, &format!("/issues/{child_id}/runs"), None, 200)
        .await;
    let child_runs = child_runs["items"].as_array().unwrap();
    assert_eq!(child_runs[0]["wake"]["reason"], "packet");
    assert_eq!(
        child_runs[0]["wake"]["parent_chain"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        child_runs[0]["wake"]["packets"].as_array().unwrap().len(),
        1
    );

    // Verify DELEGATE packet exists with status completed and full audit trail.
    let packets = env
        .call(
            Method::GET,
            &format!("/packets?goal_id={goal_id}"),
            None,
            200,
        )
        .await;
    let pkts = packets["items"].as_array().unwrap();
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0]["type"], "DELEGATE");
    assert_eq!(pkts[0]["status"], "completed");

    // Verify @mention in comment does not wake Tess. Only a job of a running goal takes messages.
    for (status, id) in [
        ("running", goal_id.as_str()),
        ("blocked", builder_issue_id.as_str()),
    ] {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query("UPDATE entities SET data=json_set(data,'$.status',?) WHERE id=?")
                    .bind(status)
                    .bind(id)
                    .execute(&mut *db)
                    .await
                    .unwrap();
            })
            .await;
    }
    env.call(
        Method::POST,
        &format!("/issues/{builder_issue_id}/comments"),
        Some(json!({"body": "@Tess please look at this"})),
        201,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let tess_runs = env
        .call(Method::GET, &format!("/runs?agent_id={tess_id}"), None, 200)
        .await;
    assert_eq!(tess_runs["items"].as_array().unwrap().len(), 1);

    // Verify delegation validation rules directly via a2a::call (self_assign, outside_space, forbidden, depth_exceeded).
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let active_id = store::id("iss");
            let sub_active_id = store::id("iss");
            let rule_goal_id = store::id("gol");
            store::add(
                &mut db,
                "goal",
                space_id,
                &json!({"id": rule_goal_id, "space_id": space_id, "title": "Rules", "type": "research", "status": "running", "phase": "working", "proposed_by": kai_id, "limits": {"minutes": 30, "tokens": 80000}, "used": {"minutes": 0, "tokens": 0}}),
            )
            .await
            .unwrap();
            store::add(
                &mut db,
                "issue",
                &rule_goal_id,
                &json!({"id": active_id, "goal_id": rule_goal_id, "space_id": space_id, "key": "top", "agent_id": kai_id, "kind": "read", "title": "Top", "brief": "", "status": "in_progress", "parent_id": null, "blocked_by": []}),
            )
            .await
            .unwrap();
            store::add(
                &mut db,
                "issue",
                &rule_goal_id,
                &json!({"id": sub_active_id, "goal_id": rule_goal_id, "space_id": space_id, "key": "sub", "agent_id": tess_id, "kind": "read", "title": "Sub", "brief": "", "status": "in_progress", "parent_id": active_id, "blocked_by": []}),
            )
            .await
            .unwrap();

            let kai_scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Issue,
                    data: json!({"id": active_id, "space_id": space_id, "goal_id": rule_goal_id}),
                },
                agent: kai_id.to_owned(),
            };
            let call_err = |scope: mcp::Scope, args: Value| {
                let d = env.daemon.clone();
                async move {
                    crate::a2a::call(&d, &scope, "issue_create", &args)
                        .await
                        .unwrap()
                        .unwrap_err()
                        .1
                }
            };
            assert_eq!(
                call_err(kai_scope.clone(), json!({"title": "s", "assignee": "Kai"})).await,
                "self_assign"
            );
            assert_eq!(
                call_err(kai_scope.clone(), json!({"title": "s", "assignee": "Out"})).await,
                "outside_space"
            );
            assert_eq!(
                call_err(kai_scope.clone(), json!({"title": "s", "assignee": "Picky"})).await,
                "forbidden"
            );
            assert_eq!(
                call_err(kai_scope.clone(), json!({"title": "s", "assignee": "Nobody"})).await,
                "outside_space"
            );

            // Sub-issue cannot delegate further (depth_exceeded).
            let tess_scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Issue,
                    data: json!({"id": sub_active_id, "space_id": space_id, "goal_id": rule_goal_id}),
                },
                agent: tess_id.to_owned(),
            };
            assert_eq!(
                call_err(tess_scope, json!({"title": "s", "assignee": "Kai"})).await,
                "depth_exceeded"
            );
        })
        .await;
}

#[tokio::test]
async fn f7_review_request_and_change_request_flow() {
    let env = server().await;
    // Create a temp git repo so candidate worktree and checks work end-to-end.
    let repo_dir = tempfile::tempdir().expect("repo dir");
    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo_dir.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {:?}", out);
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.com"]);
    fs::write(repo_dir.path().join("app.txt"), "initial\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);

    // Seed a code goal with an edit issue for Kai and a command check requiring "fixed".
    let goal_id = store::id("gol");
    let edit_issue_id = store::id("iss");
    let check_id = store::id("chk");

    let script_dir = set_fake_script(json!({
        "Kai": [
            [
                {"write": {"path": "app.txt", "content": "draft\n"}},
                {"mcp": "a2a_send", "args": {"type": "REVIEW_REQUEST", "to": "Iris", "goal_id": goal_id, "summary": "Please review app.txt", "token_budget": 12000, "input": {"issue_id": edit_issue_id}}},
                {"mcp": "issue_report", "args": {"status": "done", "summary": "Draft implemented"}},
            ],
        ],
        "Iris": [
            [
                {"mcp": "issue_report", "args": {"status": "done", "summary": "Needs fix", "verdict": "changes", "notes": [{"file": "app.txt", "line": 1, "text": "Change draft to fixed"}]}},
            ],
        ],
    }));

    // The check waits, or its automatic fix races with the CHANGE_REQUEST below and still uses Kai's first script.
    let change_requested = script_dir.path().join("change-requested");
    let check_run = format!(
        "while [ ! -e '{}' ]; do sleep 0.05; done; grep -q '^fixed$' app.txt",
        change_requested.display()
    );

    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Review Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind": "repo", "name": "app", "path": repo_dir.path().to_str().unwrap()})),
            201,
        )
        .await;
    let source_id = source["id"].as_str().unwrap();

    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Kai", "role": "builder", "title": "Builder", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let iris = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Iris", "role": "reviewer", "title": "Reviewer", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let bystander = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Bystander", "role": "reviewer", "title": "Other", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let kai_id = kai["id"].as_str().unwrap();
    let iris_id = iris["id"].as_str().unwrap();
    let bystander_id = bystander["id"].as_str().unwrap();

    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(
                &mut db,
                "goal",
                space_id,
                &json!({
                    "id": goal_id,
                    "space_id": space_id,
                    "session_id": null,
                    "title": "Fix app.txt",
                    "type": "code",
                    "status": "running",
                    "phase": "working",
                    "proposed_by": kai_id,
                    "origin": null,
                    "limits": {"minutes": 30, "tokens": 80000},
                    "used": {"minutes": 0, "tokens": 0},
                    "outcome": null,
                    "candidate": null,
                    "delivery": null,
                    "fix_rounds": 0,
                    "reason": null,
                    "started_at": store::now(),
                    "closed_at": null,
                    "created_at": store::now(),
                }),
            )
            .await
            .unwrap();
            store::add(
                &mut db,
                "issue",
                &goal_id,
                &json!({
                    "id": edit_issue_id,
                    "goal_id": goal_id,
                    "space_id": space_id,
                    "key": "edit-1",
                    "agent_id": kai_id,
                    "kind": "edit",
                    "source_id": source_id,
                    "title": "Implement app.txt",
                    "brief": "Write app.txt and request review",
                    "n": 0,
                    "parent_id": null,
                    "escalates": null,
                    "worktree_id": null,
                    "status": "todo",
                    "run_id": null,
                    "reason": null,
                    "attempt": 0,
                    "report": null,
                    "review_notes": [],
                    "blocked_by": [],
                }),
            )
            .await
            .unwrap();
            store::add(
                &mut db,
                "check",
                &goal_id,
                &json!({
                    "id": check_id,
                    "n": 0,
                    "goal_id": goal_id,
                    "kind": "command",
                    "spec": {"run": check_run},
                    "state": "pending",
                    "candidate_sha": null,
                    "evidence": "",
                }),
            )
            .await
            .unwrap();
        })
        .await;

    env.app
        .scope(async || {
            crate::goal::spawn(env.daemon.clone(), goal_id.clone());
        })
        .await;

    // Wait for Iris's review issue (created by Kai's REVIEW_REQUEST) to finish with a review note.
    wait_for(
        || async {
            let g = env
                .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
                .await;
            g["issues"].as_array().unwrap().iter().any(|i| {
                i["kind"] == "review"
                    && i["status"] == "done"
                    && !i["review_notes"].as_array().unwrap().is_empty()
            })
        },
        "Iris review issue to finish",
    )
    .await;

    let g = env
        .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
        .await;
    let review_issue = g["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "review")
        .unwrap();
    let review_issue_id = review_issue["id"].as_str().unwrap().to_owned();
    let note_id = review_issue["review_notes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Verify sender rules: Bystander (not the reviewer, and not Kai) cannot send CHANGE_REQUEST -> forbidden.
    env.app
        .scope(async || {
            let wrong_reviewer_scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Issue,
                    data: json!({"id": edit_issue_id, "space_id": space_id, "goal_id": goal_id}),
                },
                agent: bystander_id.to_owned(),
            };
            let err = crate::a2a::call(
                &env.daemon,
                &wrong_reviewer_scope,
                "a2a_send",
                &json!({"type": "CHANGE_REQUEST", "to": "Kai", "goal_id": goal_id, "summary": "Fix", "input": {"note_id": note_id}}),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(err.1, "forbidden");

            let iris_scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Issue,
                    data: json!({"id": review_issue_id, "space_id": space_id, "goal_id": goal_id}),
                },
                agent: iris_id.to_owned(),
            };
            // Iris (not the edit assignee) cannot send REVIEW_REQUEST for Kai's edit issue.
            let err = crate::a2a::call(
                &env.daemon,
                &iris_scope,
                "a2a_send",
                &json!({"type": "REVIEW_REQUEST", "to": "Kai", "goal_id": goal_id, "summary": "Review", "input": {"issue_id": edit_issue_id}}),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(err.1, "forbidden");

            // Iris cannot address CHANGE_REQUEST to someone other than the edit assignee (Kai).
            let err = crate::a2a::call(
                &env.daemon,
                &iris_scope,
                "a2a_send",
                &json!({"type": "CHANGE_REQUEST", "to": "Bystander", "goal_id": goal_id, "summary": "Wrong editor", "input": {"note_id": note_id}}),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(err.1, "forbidden");

            // Update Kai's script for the new fix issue session, then Iris sends CHANGE_REQUEST for her note to Kai!
            fs::write(
                script_dir.path().join("script.json"),
                json!({
                    "Kai": [
                        [
                            {"write": {"path": "app.txt", "content": "fixed\n"}},
                            {"mcp": "issue_report", "args": {"status": "done", "summary": "Applied requested fix"}},
                        ],
                    ],
                })
                .to_string(),
            )
            .unwrap();
            let res = crate::a2a::call(
                &env.daemon,
                &iris_scope,
                "a2a_send",
                &json!({"type": "CHANGE_REQUEST", "to": "Kai", "goal_id": goal_id, "summary": "Please change draft to fixed", "token_budget": 10000, "input": {"note_id": note_id}}),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(res["status"], "delivered");
            fs::write(&change_requested, "").unwrap();
        })
        .await;

    // Wait for Kai's fix issue to run, commit "fixed", and checks to pass -> goal reaches review.
    wait_for(
        || async {
            let g = env
                .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
                .await;
            g["status"] == "review"
        },
        "goal to reach review after CHANGE_REQUEST fix",
    )
    .await;

    // Verify both packets are listed with status completed.
    let pkts = env
        .call(
            Method::GET,
            &format!("/packets?goal_id={goal_id}"),
            None,
            200,
        )
        .await;
    let items = pkts["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "packets = {items:?}");
    let review_pkt = items
        .iter()
        .find(|p| p["type"] == "REVIEW_REQUEST")
        .unwrap();
    let change_pkt = items
        .iter()
        .find(|p| p["type"] == "CHANGE_REQUEST")
        .unwrap();
    assert_eq!(review_pkt["status"], "completed");
    assert_eq!(change_pkt["status"], "completed");

    // Verify exact ordered status sequence delivered -> awaiting -> completed per packet.
    let act = env
        .call(Method::GET, "/activity?entity=packet", None, 200)
        .await;
    let acts = act["items"].as_array().unwrap();
    for pkt in [review_pkt, change_pkt] {
        let pid = pkt["id"].as_str().unwrap();
        let seq: Vec<(&str, &str)> = acts
            .iter()
            .filter(|a| a["entity_id"] == pid)
            .map(|a| {
                (
                    a["action"].as_str().unwrap(),
                    a["data"]["status"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            seq,
            vec![
                ("packet.created", "delivered"),
                ("packet.updated", "awaiting"),
                ("packet.updated", "completed"),
            ],
            "unexpected status sequence for {pid}: {seq:?}"
        );
    }
}

#[tokio::test]
async fn f7_escalation_one_hop_at_a_time_to_human() {
    let env = server().await;
    // 3-level org chart: human <- Rhea <- Kai <- Tess
    // Dev delegates sub-issue to Tess; Tess blocks -> escalates to Kai -> Kai blocks -> escalates to Rhea -> Rhea blocks -> escalates to human.
    let script_dir = set_fake_script(json!({
        "Dev": [
            [{"mcp": "issue_create", "args": {"title": "Call prod API", "brief": "needs key", "assignee": "Tess"}}],
            [{"mcp": "issue_report", "args": {"status": "done", "summary": "Completed after Tess"}}],
        ],
        "Tess": [
            [{"mcp": "issue_report", "args": {"status": "blocked", "reason": "Need prod API key"}}],
            [{"mcp": "issue_report", "args": {"status": "done", "summary": "Called API with vault key"}}],
        ],
        "Kai": [
            [{"mcp": "issue_report", "args": {"status": "blocked", "reason": "I do not have prod key, asking Rhea"}}],
        ],
        "Rhea": [
            [{"mcp": "issue_report", "args": {"status": "blocked", "reason": "Only human has the prod API key"}}],
        ],
    }));

    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Escalation Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();

    let rhea = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Rhea", "role": "lead", "title": "VP Eng", "reports_to": "human", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let rhea_id = rhea["id"].as_str().unwrap();
    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Kai", "role": "builder", "title": "Tech Lead", "reports_to": rhea_id, "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let kai_id = kai["id"].as_str().unwrap();
    let dev = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Dev", "role": "builder", "title": "Coordinator", "reports_to": rhea_id, "can_delegate": true, "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let dev_id = dev["id"].as_str().unwrap();
    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Tess", "role": "tester", "title": "Engineer", "reports_to": kai_id, "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let tess_id = tess["id"].as_str().unwrap();
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;

    let goal_id = store::id("gol");
    let parent_issue_id = store::id("iss");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(
                &mut db,
                "goal",
                space_id,
                &json!({
                    "id": goal_id,
                    "space_id": space_id,
                    "session_id": null,
                    "title": "Deploy prod check",
                    "type": "ops",
                    "status": "running",
                    "phase": "working",
                    "proposed_by": rhea_id,
                    "origin": null,
                    "limits": {"minutes": 30, "tokens": 80000},
                    "used": {"minutes": 0, "tokens": 0},
                    "outcome": null,
                    "candidate": null,
                    "delivery": null,
                    "fix_rounds": 0,
                    "reason": null,
                    "started_at": store::now(),
                    "closed_at": null,
                    "created_at": store::now(),
                }),
            )
            .await
            .unwrap();
            store::add(
                &mut db,
                "issue",
                &goal_id,
                &json!({
                    "id": parent_issue_id,
                    "goal_id": goal_id,
                    "space_id": space_id,
                    "key": "root",
                    "agent_id": dev_id,
                    "kind": "read",
                    "source_id": null,
                    "title": "Run prod check",
                    "brief": "Delegate to Tess",
                    "n": 0,
                    "parent_id": null,
                    "escalates": null,
                    "worktree_id": null,
                    "status": "todo",
                    "run_id": null,
                    "reason": null,
                    "attempt": 0,
                    "report": null,
                    "review_notes": [],
                    "blocked_by": [],
                }),
            )
            .await
            .unwrap();
        })
        .await;

    env.app
        .scope(async || {
            crate::goal::spawn(env.daemon.clone(), goal_id.clone());
        })
        .await;

    // Wait until the escalation reaches the human and blocks the goal.
    wait_for(
        || async {
            let g = env
                .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
                .await;
            g["phase"] == "blocked"
        },
        "3-hop escalation to reach human",
    )
    .await;

    // Verify all 3 ESCALATE_APPROVAL hops occurred in order: Tess -> Kai, Kai -> Rhea, Rhea -> human.
    let pkts = env
        .call(
            Method::GET,
            &format!("/packets?goal_id={goal_id}&type=ESCALATE_APPROVAL"),
            None,
            200,
        )
        .await;
    let esc_pkts = pkts["items"].as_array().unwrap();
    assert_eq!(
        esc_pkts.len(),
        3,
        "expected 3 escalation hops, got {esc_pkts:?}"
    );
    // Returned newest first (seq DESC): [Rhea->human, Kai->Rhea, Tess->Kai]
    assert_eq!(esc_pkts[2]["from"]["agent_id"], tess_id);
    assert_eq!(esc_pkts[2]["to"]["agent_id"], kai_id);
    assert_eq!(esc_pkts[1]["from"]["agent_id"], kai_id);
    assert_eq!(esc_pkts[1]["to"]["agent_id"], rhea_id);
    assert_eq!(esc_pkts[0]["from"]["agent_id"], rhea_id);
    assert_eq!(esc_pkts[0]["to"]["kind"], "human");
    assert_eq!(esc_pkts[0]["status"], "awaiting");

    // Verify GET /questions has exactly one packet Needs-you card for the human.
    let questions = env.call(Method::GET, "/questions", None, 200).await;
    let q_items = questions["items"].as_array().unwrap();
    let pkt_questions: Vec<&Value> = q_items.iter().filter(|q| q["kind"] == "packet").collect();
    assert_eq!(pkt_questions.len(), 1, "questions = {q_items:?}");
    let human_pkt_id = esc_pkts[0]["id"].as_str().unwrap();
    assert_eq!(pkt_questions[0]["packet_id"], human_pkt_id);

    // Update script so newly spawned peers for Tess & Dev complete after human answers.
    fs::write(
        script_dir.path().join("script.json"),
        json!({
            "Tess": [
                [{"mcp": "issue_report", "args": {"status": "done", "summary": "Called API with vault key"}}],
            ],
            "Dev": [
                [{"mcp": "issue_report", "args": {"status": "done", "summary": "Completed after Tess"}}],
            ],
        })
        .to_string(),
    )
    .unwrap();

    // Human answers via POST /packets/{id}/complete -> restarts Tess, finishes goal!
    let completed = env
        .call(
            Method::POST,
            &format!("/packets/{human_pkt_id}/complete"),
            Some(json!({"answer": "the key is in the vault"})),
            200,
        )
        .await;
    assert_eq!(completed["status"], "completed");
    assert_eq!(completed["answer"], "the key is in the vault");

    wait_for(
        || async {
            let g = env
                .call(Method::GET, &format!("/goals/{goal_id}"), None, 200)
                .await;
            g["status"] == "review"
        },
        "goal to reach review after human answers escalation",
    )
    .await;

    // All escalation packets are now completed.
    let pkts_after = env
        .call(
            Method::GET,
            &format!("/packets?goal_id={goal_id}&type=ESCALATE_APPROVAL"),
            None,
            200,
        )
        .await;
    for p in pkts_after["items"].as_array().unwrap() {
        assert_eq!(p["status"], "completed", "packet = {p}");
    }
}

#[tokio::test]
async fn f7_memory_sync_and_human_dispatch_packet() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Tess": [
            [{"mcp": "issue_report", "args": {"status": "done", "summary": "Handled human dispatch"}}],
        ],
    }));
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Sync Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let other_space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Outside Space"})),
            201,
        )
        .await;
    let other_space_id = other_space["id"].as_str().unwrap();

    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Kai", "role": "lead", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Tess", "role": "tester", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let outsider = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Outsider", "role": "tester", "engine_id": "eng_fake", "space_ids": [other_space_id]})),
            201,
        )
        .await;
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let kai_id = kai["id"].as_str().unwrap();
    let tess_id = tess["id"].as_str().unwrap();
    let outsider_id = outsider["id"].as_str().unwrap();

    // Only already-shared knowledge may be copied directly to another agent.
    let note = env
        .call(
            Method::POST,
            "/memory",
            Some(json!({"scope": "space", "scope_id": space_id, "title": "API convention", "body": "Always return problem+json"})),
            201,
        )
        .await;
    let note_id = note["id"].as_str().unwrap().to_owned();

    // Seed a running goal.
    let goal_id = store::id("gol");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(
                &mut db,
                "goal",
                space_id,
                &json!({
                    "id": goal_id,
                    "space_id": space_id,
                    "session_id": null,
                    "title": "Sync & Dispatch",
                    "type": "research",
                    "status": "running",
                    "phase": "working",
                    "proposed_by": kai_id,
                    "origin": null,
                    "limits": {"minutes": 30, "tokens": 80000},
                    "used": {"minutes": 0, "tokens": 0},
                    "outcome": null,
                    "candidate": null,
                    "delivery": null,
                    "fix_rounds": 0,
                    "reason": null,
                    "started_at": store::now(),
                    "closed_at": null,
                    "created_at": store::now(),
                }),
            )
            .await
            .unwrap();
        })
        .await;

    let private=env.call(Method::POST,"/memory",Some(json!({"scope":"agent","scope_id":kai_id,"title":"Private","body":"Personal technique"})),201).await;
    // 1) MEMORY_SYNC copies note to Tess's scope without starting any turn.
    env.app
        .scope(async || {
            let scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Session,
                    data: json!({"id": "ses_test", "space_id": space_id}),
                },
                agent: kai_id.to_owned(),
            };
            let rejected = crate::a2a::call(
                &env.daemon,
                &scope,
                "a2a_send",
                &json!({
                    "type":"MEMORY_SYNC","to":tess_id,"goal_id":goal_id,"summary":"Private copy",
                    "input":{"note_ids":[private["id"]],"scope":"agent"}
                }),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(rejected.1, "forbidden");
            let res = crate::a2a::call(
                &env.daemon,
                &scope,
                "a2a_send",
                &json!({
                    "type": "MEMORY_SYNC",
                    "to": tess_id,
                    "goal_id": goal_id,
                    "summary": "Share API convention",
                    "input": {"note_ids": [note_id], "scope": "agent"},
                }),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(res["status"], "completed");
        })
        .await;

    let tess_notes = env
        .call(
            Method::GET,
            &format!("/memory?scope=agent&scope_id={tess_id}"),
            None,
            200,
        )
        .await;
    assert_eq!(tess_notes["items"].as_array().unwrap().len(), 1);
    assert_eq!(tess_notes["items"][0]["title"], "API convention");
    let tess_runs = env
        .call(Method::GET, &format!("/runs?agent_id={tess_id}"), None, 200)
        .await;
    assert_eq!(
        tess_runs["items"].as_array().unwrap().len(),
        0,
        "MEMORY_SYNC must not start a turn"
    );

    // 2) Human POST /packets to outsider -> 422 outside_space.
    let (status, err, _) = env
        .call_raw(
            Method::POST,
            "/packets",
            Some(json!({
                "type": "DELEGATE",
                "to_agent_id": outsider_id,
                "goal_id": goal_id,
                "summary": "Should fail",
            })),
            &[],
        )
        .await;
    assert_eq!(status, 422, "err = {err}");
    assert_eq!(err["code"], "outside_space");

    // 3) Human POST /packets DELEGATE to Tess -> creates top-level issue, runs, completes packet.
    let dispatched = env
        .call(
            Method::POST,
            "/packets",
            Some(json!({
                "type": "DELEGATE",
                "to_agent_id": tess_id,
                "goal_id": goal_id,
                "summary": "Audit idempotency keys",
                "token_budget": 15000,
            })),
            201,
        )
        .await;
    let pkt_id = dispatched["id"].as_str().unwrap();
    assert_eq!(dispatched["from"]["kind"], "human");
    assert_eq!(dispatched["to"]["agent_id"], tess_id);
    assert_eq!(dispatched["status"], "delivered");

    wait_for(
        || async {
            let p = env
                .call(Method::GET, &format!("/packets/{pkt_id}"), None, 200)
                .await;
            p["status"] == "completed"
        },
        "human-dispatched DELEGATE packet to complete",
    )
    .await;

    // Verify GET /agents/{id}/stats returns valid 7-day metrics matching OpenAPI AgentStats.
    let stats = env
        .call(Method::GET, &format!("/agents/{tess_id}/stats"), None, 200)
        .await;
    assert_eq!(stats["window_days"], 7);
    assert_eq!(stats["issues"], 1);
    assert_eq!(stats["success_rate"], 1.0);
}

#[tokio::test]
async fn f7_security_and_edge_cases() {
    let env = server().await;
    let _script = set_fake_script(json!({
        "Tess": [
            [
                {"mcp": "issue_report", "args": {"status": "done", "summary": "Over budget"}},
                {"usage": {"inputTokens": 400, "outputTokens": 200, "totalTokens": 600}},
            ],
        ],
    }));

    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Sec Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let other_space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Other Sec Space"})),
            201,
        )
        .await;
    let other_space_id = other_space["id"].as_str().unwrap();

    // Non-boolean can_delegate rejected with 400.
    let (status, _, _) = env
        .call_raw(
            Method::POST,
            "/agents",
            Some(json!({"name": "BadFlag", "role": "lead", "can_delegate": "yes", "engine_id": "eng_fake", "space_ids": [space_id]})),
            &[],
        )
        .await;
    assert_eq!(status, 400);

    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Kai", "role": "lead", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Tess", "role": "tester", "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    let no_mem = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "NoMem", "role": "tester", "memory_on": false, "engine_id": "eng_fake", "space_ids": [space_id]})),
            201,
        )
        .await;
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let kai_id = kai["id"].as_str().unwrap();
    let tess_id = tess["id"].as_str().unwrap();
    let no_mem_id = no_mem["id"].as_str().unwrap();

    // Note in other space (invisible to Kai).
    let secret_note = env
        .call(
            Method::POST,
            "/memory",
            Some(json!({"scope": "space", "scope_id": other_space_id, "title": "Secret", "body": "Do not leak"})),
            201,
        )
        .await;
    let secret_note_id = secret_note["id"].as_str().unwrap().to_owned();

    let goal_id = store::id("gol");
    let other_goal_id = store::id("gol");
    let issue_id = store::id("iss");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for gid in [&goal_id, &other_goal_id] {
                store::add(
                    &mut db,
                    "goal",
                    space_id,
                    &json!({"id": gid, "space_id": space_id, "title": "G", "type": "research", "status": "running", "phase": "working", "proposed_by": kai_id, "limits": {"minutes": 30, "tokens": 80000}, "used": {"minutes": 0, "tokens": 0}}),
                )
                .await
                .unwrap();
            }
            store::add(
                &mut db,
                "issue",
                &goal_id,
                &json!({"id": issue_id, "goal_id": goal_id, "space_id": space_id, "key": "i1", "agent_id": kai_id, "kind": "read", "title": "I", "brief": "", "status": "in_progress", "parent_id": null, "blocked_by": []}),
            )
            .await
            .unwrap();

            // 1) Cross-goal a2a_send from inside an issue is rejected.
            let issue_scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Issue,
                    data: json!({"id": issue_id, "space_id": space_id, "goal_id": goal_id}),
                },
                agent: kai_id.to_owned(),
            };
            let err = crate::a2a::call(
                &env.daemon,
                &issue_scope,
                "a2a_send",
                &json!({"type": "DELEGATE", "to": tess_id, "goal_id": other_goal_id, "summary": "Cross-goal"}),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(err.1, "outside_space");

            // 2) MEMORY_SYNC rejects out-of-scope note and memory_on=false.
            let err = crate::a2a::call(
                &env.daemon,
                &issue_scope,
                "a2a_send",
                &json!({"type": "MEMORY_SYNC", "to": tess_id, "goal_id": goal_id, "summary": "Leak", "input": {"note_ids": [secret_note_id], "scope": "agent"}}),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(err.1, "forbidden");

            let no_mem_scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Session,
                    data: json!({"id": "ses_test", "space_id": space_id}),
                },
                agent: no_mem_id.to_owned(),
            };
            let err = crate::a2a::call(
                &env.daemon,
                &no_mem_scope,
                "a2a_send",
                &json!({"type": "MEMORY_SYNC", "to": tess_id, "goal_id": goal_id, "summary": "NoMem", "input": {"note_ids": [secret_note_id], "scope": "agent"}}),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert_eq!(err.1, "forbidden");
        })
        .await;

    // 3) Packet token_budget overrun blocks the issue instead of completing the packet.
    let over_pkt = env
        .call(
            Method::POST,
            "/packets",
            Some(json!({"type": "DELEGATE", "to_agent_id": tess_id, "goal_id": other_goal_id, "summary": "Tight budget", "token_budget": 100})),
            201,
        )
        .await;
    let over_pkt_id = over_pkt["id"].as_str().unwrap();
    // Completing an agent-addressed packet via POST /packets/{id}/complete is forbidden.
    let (status, err, _) = env
        .call_raw(
            Method::POST,
            &format!("/packets/{over_pkt_id}/complete"),
            Some(json!({"answer": "override"})),
            &[],
        )
        .await;
    assert_eq!(status, 403, "err = {err}");

    wait_for(
        || async {
            let g = env
                .call(Method::GET, &format!("/goals/{other_goal_id}"), None, 200)
                .await;
            g["phase"] == "blocked"
        },
        "over-budget packet issue to block",
    )
    .await;
    let over_after = env
        .call(Method::GET, &format!("/packets/{over_pkt_id}"), None, 200)
        .await;
    assert_ne!(
        over_after["status"], "completed",
        "over-budget packet must not complete"
    );

    // 4) Human ESCALATE_APPROVAL requires non-empty answer, and cancelling the goal settles it out of /questions.
    let esc_pkt_id = env
        .app
        .scope(async || {
            let scope = mcp::Scope {
                chat: crate::chat::Chat {
                    kind: crate::chat::Kind::Session,
                    data: json!({"id": "ses_test", "space_id": space_id}),
                },
                agent: kai_id.to_owned(),
            };
            let res = crate::a2a::call(
                &env.daemon,
                &scope,
                "a2a_send",
                &json!({"type": "ESCALATE_APPROVAL", "goal_id": goal_id, "summary": "Need approval", "input": {"question": "Approve deploy?"}}),
            )
            .await
            .unwrap()
            .unwrap();
            res["packet_id"].as_str().unwrap().to_owned()
        })
        .await;

    let (status, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/packets/{esc_pkt_id}/complete"),
            Some(json!({"answer": "   "})),
            &[],
        )
        .await;
    assert_eq!(status, 400);

    env.call(Method::POST, &format!("/goals/{goal_id}/cancel"), None, 202)
        .await;
    let qs = env.call(Method::GET, "/questions", None, 200).await;
    assert!(
        !qs["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["packet_id"] == esc_pkt_id),
        "closed goal packet must not remain in /questions"
    );
}

mod access;
mod agents;
mod api_contract;
mod askmode;
mod blockers;
mod branches;
mod chat;
mod connections;
mod cutover;
mod engine_files;
mod external_history;
mod goals;
mod handoff;
mod home;
mod job_chat;
mod lifecycle;
mod login;
mod login_required;
mod network;
mod onboarding;
mod ops;
mod pairing_request;
mod permission;
mod repairs;
mod reports;
mod security;
mod shared_base;
mod skill_library;
mod sources;
mod spaces;
mod takeover;
mod terminal;
mod tree;
mod turn;
mod turn_end;
mod turn_start;
mod usage;
mod work;

#[tokio::test]
async fn fs_dirs_lists_subdirectories_and_flags_repos() {
    let env = server().await;
    let root = tempfile::tempdir().expect("root");
    fs::create_dir_all(root.path().join("alpha/.git")).unwrap();
    fs::create_dir_all(root.path().join("beta")).unwrap();
    fs::create_dir_all(root.path().join(".hidden")).unwrap();
    fs::write(root.path().join("file.txt"), "x").unwrap();
    let path = root.path().canonicalize().unwrap();
    let url = format!("/fs/dirs?path={}", path.display());
    let listing = env.call(Method::GET, &url, None, 200).await;
    assert_eq!(
        listing["entries"],
        json!([{"name":"alpha","is_repo":true},{"name":"beta","is_repo":false}])
    );
    assert_eq!(listing["is_repo"], false);
    env.call(Method::GET, "/fs/dirs?path=relative", None, 400)
        .await;
    env.call(Method::GET, &format!("{url}/missing"), None, 400)
        .await;
}

#[tokio::test]
async fn existing_session_mode_keeps_the_branch_and_rejects_unusable_ones() {
    let env = server().await;
    let repo_dir = tempfile::tempdir().expect("repo dir");
    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo_dir.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.com"]);
    fs::write(repo_dir.path().join("app.txt"), "initial\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);
    run_git(&["branch", "topic"]);
    run_git(&["branch", "busy"]);

    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "existing"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let (_, _, etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", etag.as_deref().unwrap())],
    )
    .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind": "repo", "name": "app", "path": repo_dir.path().to_str().unwrap()})),
            201,
        )
        .await;
    let source_id = source["id"].as_str().unwrap();
    let sessions = format!("/spaces/{space_id}/sessions");
    let create = |branch: &str, want: u16| {
        env.call(
            Method::POST,
            &sessions,
            Some(json!({"mode": "existing", "source_id": source_id, "branch": branch, "lead_agent_id": agent_id})),
            want,
        )
    };

    let session = create("topic", 201).await;
    let worktree_id = session["worktree_id"].as_str().unwrap().to_owned();
    let tree = env
        .call(Method::GET, &format!("/spaces/{space_id}/tree"), None, 200)
        .await;
    let path = tree["repos"][0]["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == worktree_id.as_str())
        .unwrap()["path"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(run_git(&["-C", &path, "branch", "--show-current"]), "topic");

    let stored = tree["repos"][0]["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == worktree_id.as_str())
        .unwrap();
    crate::http::session::remove_new_worktree(repo_dir.path(), stored, false).await;
    assert!(!Path::new(&path).exists());
    run_git(&["rev-parse", "--verify", "refs/heads/topic"]);
    let tree = env
        .call(Method::GET, &format!("/spaces/{space_id}/tree"), None, 200)
        .await;
    assert!(
        tree["repos"][0]["worktrees"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["id"] != worktree_id.as_str()),
        "{tree}"
    );
    let listed = env.call(Method::GET, &sessions, None, 200).await;
    let removed = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == session["id"])
        .unwrap();
    assert_eq!(removed["in_history"], true, "{listed}");

    let missing = create("nope", 404).await;
    assert!(
        missing["detail"]
            .as_str()
            .unwrap()
            .contains("does not exist locally"),
        "{missing}"
    );
    let current = create("main", 409).await;
    assert!(
        current["detail"]
            .as_str()
            .unwrap()
            .contains("already checked out"),
        "{current}"
    );
    let other = tempfile::tempdir().unwrap();
    let other_path = other.path().join("wt");
    run_git(&[
        "worktree",
        "add",
        "--",
        other_path.to_str().unwrap(),
        "busy",
    ]);
    let busy = create("busy", 409).await;
    assert!(
        busy["detail"]
            .as_str()
            .unwrap()
            .contains("already checked out"),
        "{busy}"
    );
    run_git(&["rev-parse", "--verify", "refs/heads/busy"]);
}

#[tokio::test]
async fn worktree_sync_and_removal_handles_stale_external_and_history_sessions() {
    let env = server().await;
    let repo_dir = tempfile::tempdir().expect("repo dir");
    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo_dir.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.com"]);
    fs::write(repo_dir.path().join("app.txt"), "initial\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);
    run_git(&["branch", "ext-branch"]);
    run_git(&["branch", "free-branch"]);

    let ext_dir = tempfile::tempdir().expect("external wt dir");
    let ext_path = ext_dir.path().join("ext");
    run_git(&[
        "worktree",
        "add",
        "--",
        ext_path.to_str().unwrap(),
        "ext-branch",
    ]);

    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "wt-sync"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let (_, _, etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", etag.as_deref().unwrap())],
    )
    .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind": "repo", "name": "app", "path": repo_dir.path().to_str().unwrap()})),
            201,
        )
        .await;
    let source_id = source["id"].as_str().unwrap();

    // 1. A worktree session on a legos/ses_* branch, as older versions named them by themselves.
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "branch", "source_id": source_id, "branch": "legos/ses_older", "from_branch": "main", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let session_id = session["id"].as_str().unwrap();
    let wt_id = session["worktree_id"].as_str().unwrap();
    let branch_name = "legos/ses_older".to_owned();

    // 2. /branches reports live Studio worktree_id and checked_out_elsewhere accurately.
    let branches = env
        .call(
            Method::GET,
            &format!("/sources/{source_id}/branches"),
            None,
            200,
        )
        .await;
    let find_branch = |list: &Value, name: &str| {
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == name)
            .cloned()
    };
    let studio_b = find_branch(&branches, &branch_name).expect("studio branch");
    assert_eq!(studio_b["worktree_id"], wt_id);
    assert_eq!(studio_b["checked_out_elsewhere"], false);
    let ext_b = find_branch(&branches, "ext-branch").expect("ext branch");
    assert!(ext_b["worktree_id"].is_null());
    assert_eq!(ext_b["checked_out_elsewhere"], true);
    let free_b = find_branch(&branches, "free-branch").expect("free branch");
    assert!(free_b["worktree_id"].is_null());
    assert_eq!(free_b["checked_out_elsewhere"], false);

    // 3. DELETE /worktrees/{id} rejects while session is active (not in history).
    env.call(Method::DELETE, &format!("/worktrees/{wt_id}"), None, 409)
        .await;

    // 4. Moving session to history allows DELETE /worktrees/{id} and cleans empty legos/ses_* branch.
    env.call(
        Method::PATCH,
        &format!("/sessions/{session_id}"),
        Some(json!({"in_history": true})),
        200,
    )
    .await;
    env.call(Method::DELETE, &format!("/worktrees/{wt_id}"), None, 204)
        .await;
    let branches_after = env
        .call(
            Method::GET,
            &format!("/sources/{source_id}/branches"),
            None,
            200,
        )
        .await;
    assert!(
        find_branch(&branches_after, &branch_name).is_none(),
        "empty legos/ses_* branch should be cleaned up: {branches_after}"
    );
    let tree_after = env
        .call(Method::GET, &format!("/spaces/{space_id}/tree"), None, 200)
        .await;
    let history_entry = tree_after["loose_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == session_id)
        .expect("removed-worktree session must remain visible in Session history");
    assert_eq!(history_entry["in_history"], true, "{tree_after}");
    // Restoring a session whose worktree was removed must fail with 409 Conflict.
    env.call(
        Method::PATCH,
        &format!("/sessions/{session_id}"),
        Some(json!({"in_history": false})),
        409,
    )
    .await;

    // 4b. Reopening a committed legos/ses_* branch via existing mode and removing its worktree keeps the branch.
    let committed_branch = "legos/ses_committed_keep";
    run_git(&["checkout", "-b", committed_branch]);
    fs::write(repo_dir.path().join("unique.txt"), "keep me\n").unwrap();
    run_git(&["add", "unique.txt"]);
    run_git(&["commit", "-m", "unique work"]);
    run_git(&["checkout", "main"]);
    let reopened = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "existing", "source_id": source_id, "branch": committed_branch, "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let reopened_wt = reopened["worktree_id"].as_str().unwrap();
    env.call(
        Method::PATCH,
        &format!("/sessions/{}", reopened["id"].as_str().unwrap()),
        Some(json!({"in_history": true})),
        200,
    )
    .await;
    env.call(
        Method::DELETE,
        &format!("/worktrees/{reopened_wt}"),
        None,
        204,
    )
    .await;
    run_git(&[
        "rev-parse",
        "--verify",
        &format!("refs/heads/{committed_branch}"),
    ]);

    // 5. Workspace Explorer (files + diff) still works on an external checkout after switching branches locally.
    let checkout_session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "checkout", "source_id": source_id, "branch": "main", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let checkout_wt_id = checkout_session["worktree_id"].as_str().unwrap();
    run_git(&["checkout", "-b", "switched-locally"]);
    fs::write(
        repo_dir.path().join("app.txt"),
        "edited on switched branch\n",
    )
    .unwrap();
    let files = env
        .call(
            Method::GET,
            &format!("/worktrees/{checkout_wt_id}/files"),
            None,
            200,
        )
        .await;
    assert!(
        files["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["name"] == "app.txt"),
        "{files}"
    );
    let diff = env
        .call(
            Method::GET,
            &format!("/worktrees/{checkout_wt_id}/diff"),
            None,
            200,
        )
        .await;
    assert!(
        diff["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file["path"] == "app.txt"),
        "{diff}"
    );
    run_git(&["checkout", "--", "app.txt"]);
    run_git(&["checkout", "main"]);
    env.call(
        Method::PATCH,
        &format!("/sessions/{}", checkout_session["id"].as_str().unwrap()),
        Some(json!({"in_history": true})),
        200,
    )
    .await;
    env.call(
        Method::DELETE,
        &format!("/worktrees/{checkout_wt_id}"),
        None,
        204,
    )
    .await;

    // 6. Removing a Studio worktree folder outside Studio hides it from /branches, rejects reuse, and allows detach_source.
    let session2 = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "existing", "source_id": source_id, "branch": "free-branch", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let wt2_id = session2["worktree_id"].as_str().unwrap();
    let tree = env
        .call(Method::GET, &format!("/spaces/{space_id}/tree"), None, 200)
        .await;
    let wt2 = tree["repos"][0]["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == wt2_id)
        .unwrap();
    crate::http::session::remove_new_worktree(repo_dir.path(), wt2, false).await;

    let branches_stale = env
        .call(
            Method::GET,
            &format!("/sources/{source_id}/branches"),
            None,
            200,
        )
        .await;
    let free_after = find_branch(&branches_stale, "free-branch").expect("free-branch");
    assert!(
        free_after["worktree_id"].is_null(),
        "stale worktree must not be returned in /branches: {free_after}"
    );
    assert_eq!(free_after["checked_out_elsewhere"], false);

    // Forking a session whose worktree is gone, or reusing that worktree, fails with 409 Conflict.
    env.call(
        Method::POST,
        &format!("/sessions/{}/fork", session2["id"].as_str().unwrap()),
        Some(json!({"message_id": "msg_any"})),
        409,
    )
    .await;
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sessions"),
        Some(json!({"mode": "reuse", "source_id": source_id, "worktree_id": wt2_id, "lead_agent_id": agent_id})),
        409,
    )
    .await;

    // Detaching source succeeds even though a stale worktree record existed in DB.
    env.call(Method::DELETE, &format!("/sources/{source_id}"), None, 204)
        .await;
}

#[tokio::test]
async fn prunable_worktree_folder_deleted_outside_git_is_not_checked_out_elsewhere() {
    let env = server().await;
    let repo_dir = tempfile::tempdir().expect("repo dir");
    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo_dir.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.com"]);
    fs::write(repo_dir.path().join("app.txt"), "initial\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);
    run_git(&["branch", "stale-branch"]);
    run_git(&["branch", "unmounted-ext"]);

    // Create an unrelated external worktree and simulate an unmounted drive (missing dir).
    let unmounted_dir = tempfile::tempdir().expect("unmounted dir");
    let unmounted_path = unmounted_dir.path().join("ext-unmounted");
    run_git(&[
        "worktree",
        "add",
        "--",
        unmounted_path.to_str().unwrap(),
        "unmounted-ext",
    ]);
    fs::remove_dir_all(&unmounted_path).unwrap();

    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "prunable-wt"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let (_, _, etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", etag.as_deref().unwrap())],
    )
    .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind": "repo", "name": "app", "path": repo_dir.path().to_str().unwrap()})),
            201,
        )
        .await;
    let source_id = source["id"].as_str().unwrap();

    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "existing", "source_id": source_id, "branch": "stale-branch", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let wt_id = session["worktree_id"].as_str().unwrap();
    let tree = env
        .call(Method::GET, &format!("/spaces/{space_id}/tree"), None, 200)
        .await;
    let wt_path = tree["repos"][0]["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == wt_id)
        .unwrap()["path"]
        .as_str()
        .unwrap()
        .to_owned();

    // Remove the folder directly (leaving a `prunable` git worktree registration).
    fs::remove_dir_all(&wt_path).unwrap();

    let branches = env
        .call(
            Method::GET,
            &format!("/sources/{source_id}/branches"),
            None,
            200,
        )
        .await;
    let stale = branches["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "stale-branch")
        .expect("stale-branch");
    assert!(stale["worktree_id"].is_null(), "{stale}");
    assert_eq!(stale["checked_out_elsewhere"], false, "{stale}");

    // Reopening the Studio branch in `existing` mode cleans ONLY the Studio registration and succeeds.
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sessions"),
        Some(json!({"mode": "existing", "source_id": source_id, "branch": "stale-branch", "lead_agent_id": agent_id})),
        201,
    )
    .await;

    // The unrelated external prunable worktree registration must remain intact (no repo-wide prune).
    let porcelain = run_git(&["worktree", "list", "--porcelain"]);
    assert!(
        porcelain.contains("branch refs/heads/unmounted-ext"),
        "unrelated external worktree registration must not be pruned: {porcelain}"
    );

    // Attempting to open the unavailable external worktree branch must fail with 409 instead of pruning it.
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sessions"),
        Some(json!({"mode": "existing", "source_id": source_id, "branch": "unmounted-ext", "lead_agent_id": agent_id})),
        409,
    )
    .await;
}

#[tokio::test]
async fn permission_request_allows_safe_legos_mcp_and_blocks_writes_and_spoofs() {
    let env = server().await;
    let engine = env.daemon.engines[0].clone();
    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "perm-test"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let (_, _, etag) = env
        .call_raw(Method::GET, &format!("/spaces/{space_id}"), None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{space_id}"),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", etag.as_deref().unwrap())],
    )
    .await;
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let session_id = session["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/sessions/{session_id}/access"),
        Some(json!({"level": "plan"})),
        200,
    )
    .await;
    let agent = json!({"id": agent_id, "engine_id": engine.id()});
    let options = json!([
        {"optionId": "allow_once", "kind": "allow_once", "name": "Allow once"},
        {"optionId": "reject_once", "kind": "reject_once", "name": "Reject"}
    ]);
    let issue_chat = crate::chat::Chat {
        kind: crate::chat::Kind::Issue,
        data: json!({"id": "iss_test", "space_id": space_id, "kind": "read"}),
    };
    let session_chat = crate::chat::Chat {
        kind: crate::chat::Kind::Session,
        data: json!({"id": session_id, "space_id": space_id, "access": "plan"}),
    };

    let req = |title: &str, raw_input: Value| {
        json!({
            "options": options,
            "toolCall": {"title": title, "kind": "execute", "rawInput": raw_input}
        })
    };

    env.app
        .scope(async || {
            // Read-only issue allows issue_report.
            let ok = crate::permission::request(
                &env.daemon,
                &issue_chat,
                &agent,
                &engine,
                &req(
                    "mcp.legos.issue_report",
                    json!({"status": "done", "summary": "ok"}),
                ),
            )
            .await
            .unwrap();
            assert_eq!(ok["outcome"]["optionId"], "allow_once", "{ok}");

            // Read-only issue rejects mutating Legos MCP tools, spoofed commands, and external tools.
            for (title, raw) in [
                ("mcp.legos.memory_save", json!({"text": "x"})),
                ("mcp.legos.issue_create", json!({"title": "x"})),
                ("mcp.legos.issue_report", json!({"command": "echo hi"})),
                ("mcp.codex_apps.github.get_pr_info", json!({})),
            ] {
                let denied = crate::permission::request(
                    &env.daemon,
                    &issue_chat,
                    &agent,
                    &engine,
                    &req(title, raw),
                )
                .await
                .unwrap();
                assert_eq!(
                    denied["outcome"]["optionId"], "reject_once",
                    "{title}: {denied}"
                );
            }

            // Plan-mode session allows goal_propose, rejects memory_save and issue_report.
            let propose = crate::permission::request(
                &env.daemon,
                &session_chat,
                &agent,
                &engine,
                &req("mcp.legos.goal_propose", json!({"title": "Plan"})),
            )
            .await
            .unwrap();
            assert_eq!(propose["outcome"]["optionId"], "allow_once", "{propose}");

            for title in ["mcp.legos.memory_save", "mcp.legos.issue_report"] {
                let denied = crate::permission::request(
                    &env.daemon,
                    &session_chat,
                    &agent,
                    &engine,
                    &req(title, json!({})),
                )
                .await
                .unwrap();
                assert_eq!(
                    denied["outcome"]["optionId"], "reject_once",
                    "{title}: {denied}"
                );
            }
        })
        .await;

    // User-configured MCP servers cannot take the reserved 'legos' name.
    for reserved in ["legos", "Legos"] {
        env.call(
            Method::POST,
            "/mcp-servers",
            Some(json!({
                "name": reserved,
                "transport": "http",
                "endpoint": "https://example.com/mcp"
            })),
            400,
        )
        .await;
    }
}

async fn setup_proposal_session(env: &Env) -> (String, String, String, String) {
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Proposal Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let kai = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "Kai",
                "role": "lead",
                "title": "Lead",
                "engine_id": "eng_fake",
                "can_lead": true,
                "space_ids": [space_id],
            })),
            201,
        )
        .await;
    let kai_id = kai["id"].as_str().unwrap().to_owned();
    let tess = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({
                "name": "Tess",
                "role": "builder",
                "title": "Builder",
                "engine_id": "eng_other",
                "can_lead": false,
                "space_ids": [space_id],
            })),
            201,
        )
        .await;
    let tess_id = tess["id"].as_str().unwrap().to_owned();
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(
                json!({"title": "Interactive proposals", "mode": "none", "lead_agent_id": kai_id}),
            ),
            201,
        )
        .await;
    let session_id = session["id"].as_str().unwrap().to_owned();
    (space_id, kai_id, tess_id, session_id)
}

async fn probe_proposal_engines(env: &Env) {
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    env.call(
        Method::POST,
        "/engines/eng_other/test",
        Some(json!({})),
        200,
    )
    .await;
}

async fn send_session_msg(env: &Env, session_id: &str, key: &str, text: &str) -> Value {
    let path = format!("/sessions/{session_id}/messages");
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &path,
            Some(json!({"text": text})),
            &[("Idempotency-Key", key)],
        )
        .await;
    assert_eq!(status, 202, "POST {path} returned {status}: {body}");
    body
}

async fn wait_for_session_text(env: &Env, session_id: &str, needle: &str) {
    wait_for(
        || async {
            let msgs = env
                .call(
                    Method::GET,
                    &format!("/sessions/{session_id}/messages"),
                    None,
                    200,
                )
                .await;
            msgs["items"].as_array().is_some_and(|items| {
                items.iter().any(|m| {
                    m["state"] == "completed"
                        && m["parts"].as_array().is_some_and(|parts| {
                            parts
                                .iter()
                                .any(|p| p["text"].as_str().is_some_and(|t| t.contains(needle)))
                        })
                })
            })
        },
        needle,
    )
    .await;
}

#[tokio::test]
async fn goal_propose_creates_lists_in_prompt_and_revises_in_place() {
    let env = server().await;
    let (space_id, kai_id, tess_id, session_id) = setup_proposal_session(&env).await;
    let script_dir = set_fake_script(json!({
        "Kai": [[
            {"mcp": "goal_propose", "args": {
                "title": "Goal One",
                "done_criteria": ["First area inspected"],
                "issues": [{"key": "i1", "agent": "Tess", "kind": "read", "title": "Inspect one"}]
            }},
            {"mcp": "goal_propose", "args": {
                "title": "Goal Two",
                "done_criteria": ["Second area inspected"],
                "issues": [{"key": "i2", "agent": "Tess", "kind": "read", "title": "Inspect two"}]
            }},
            {"text": "Proposed two independent goals."}
        ]]
    }));
    probe_proposal_engines(&env).await;

    send_session_msg(&env, &session_id, "k-propose-two", "Propose two tasks").await;
    wait_for_session_text(&env, &session_id, "Proposed two independent goals.").await;

    let goals = env
        .call(Method::GET, &format!("/spaces/{space_id}/goals"), None, 200)
        .await;
    let items = goals["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "expected 2 proposed goals: {goals}");
    assert!(items.iter().all(|g| g["status"] == "proposed"));
    let goal1 = items.iter().find(|g| g["title"] == "Goal One").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let goal2 = items.iter().find(|g| g["title"] == "Goal Two").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Verify compose() includes open proposed goals as "id — title" for the lead agent.
    let prompt = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = crate::chat::ensure(&mut db, crate::chat::Kind::Session, &session_id)
                .await
                .unwrap();
            let (agent, _) = store::get(&mut db, "agent", &kai_id).await.unwrap();
            let engine = env.daemon.engine("eng_fake").unwrap();
            crate::turn::compose(
                &env.daemon,
                &chat,
                &agent,
                engine,
                "Revise Goal One",
                "",
                true,
                None,
            )
            .await
            .unwrap()
            .0
        })
        .await;
    assert!(
        prompt.contains(&format!("- {goal1} — Goal One"))
            && prompt.contains(&format!("- {goal2} — Goal Two")),
        "compose() must list open proposed goals for lead agent: {prompt}"
    );

    // Revise Goal One in place with goal_id: replaces issues with ordered steps, no new goal.
    fs::write(
        script_dir.path().join("script.json"),
        json!({
            "Kai": [[
                {"mcp": "goal_propose", "args": {
                    "goal_id": goal1,
                    "title": "Goal One Revised",
                    "done_criteria": ["Both ordered steps complete"],
                    "issues": [
                        {"key": "step-a", "agent": "Tess", "kind": "read", "title": "First step"},
                        {"key": "step-b", "agent": "Tess", "kind": "read", "title": "Second step", "blocked_by": ["step-a"]}
                    ]
                }},
                {"text": "Updated Goal One."}
            ]]
        })
        .to_string(),
    )
    .unwrap();
    env.daemon.peers.clear();
    send_session_msg(
        &env,
        &session_id,
        "k-revise-g1",
        "Revise \"Goal One\": split into two ordered steps",
    )
    .await;
    wait_for_session_text(&env, &session_id, "Updated Goal One.").await;

    let goals_after_edit = env
        .call(Method::GET, &format!("/spaces/{space_id}/goals"), None, 200)
        .await;
    let edit_items = goals_after_edit["items"].as_array().unwrap();
    assert_eq!(edit_items.len(), 2, "edit must not create a new goal");
    assert!(edit_items.iter().all(|g| g["status"] == "proposed"));
    let g1 = env
        .call(Method::GET, &format!("/goals/{goal1}"), None, 200)
        .await;
    assert_eq!(g1["title"], "Goal One Revised");
    let g1_issues = g1["issues"].as_array().unwrap();
    assert_eq!(g1_issues.len(), 2, "{g1}");
    assert_eq!(g1_issues[0]["key"], "step-a");
    assert_eq!(g1_issues[1]["key"], "step-b");
    assert_eq!(g1_issues[1]["blocked_by"], json!(["step-a"]));
    assert_eq!(g1_issues[0]["agent_id"], tess_id);
}

#[tokio::test]
async fn goal_reply_pending_question_beats_ambiguous_go() {
    let env = server().await;
    let (space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "Thanks for answering the question."}]]
    }));
    probe_proposal_engines(&env).await;

    // Seed two proposed goals and a pending ask_user question in the same session.
    let q_id = store::id("qst");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for title in ["Goal One", "Goal Two"] {
                let id = store::id("gol");
                store::add(
                    &mut db,
                    "goal",
                    &space_id,
                    &json!({
                        "id": id,
                        "space_id": space_id,
                        "session_id": session_id,
                        "title": title,
                        "type": "research",
                        "status": "proposed",
                        "proposed_by": kai_id,
                        "limits": {"minutes": 30, "tokens": 80000},
                        "used": {"minutes": 0, "tokens": 0},
                        "created_at": store::now(),
                    }),
                )
                .await
                .unwrap();
            }
            store::add(
                &mut db,
                "question",
                &session_id,
                &json!({
                    "id": q_id,
                    "session_id": session_id,
                    "agent_id": kai_id,
                    "question": "Go ahead with the draft?",
                    "state": "pending",
                    "created_at": store::now(),
                    "options": ["go", "wait"],
                }),
            )
            .await
            .unwrap();
        })
        .await;

    // 1. While a question is pending, "go" answers the question instead of hitting Ambiguous.
    let answer_res = send_session_msg(&env, &session_id, "k-answer-q", "go").await;
    assert_eq!(answer_res["answered_card"], q_id, "{answer_res}");
    assert_eq!(answer_res["routed_to"], json!([kai_id]), "{answer_res}");
    wait_for_session_text(&env, &session_id, "Thanks for answering the question.").await;

    let goals = env
        .call(Method::GET, &format!("/spaces/{space_id}/goals"), None, 200)
        .await;
    assert!(
        goals["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["status"] == "proposed"),
        "neither goal should start while answering pending question: {goals}"
    );

    // 2. Now that no question is pending, "go" with 2 proposals returns Start task guidance.
    let go_res = send_session_msg(&env, &session_id, "k-go-ambiguous", "go").await;
    assert_eq!(go_res["routed_to"].as_array().unwrap().len(), 0, "{go_res}");
    assert!(go_res["answered_card"].is_null(), "{go_res}");
    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    let last_text = msgs["items"].as_array().unwrap().last().unwrap()["parts"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        last_text.contains("2 proposed tasks") && last_text.contains("Start task"),
        "expected Start task guidance reply, got: {last_text}"
    );
}

#[tokio::test]
async fn goal_propose_running_conflict_and_chat_while_running() {
    let env = server().await;
    let (space_id, kai_id, tess_id, session_id) = setup_proposal_session(&env).await;
    let goal1 = store::id("gol");
    let goal2 = store::id("gol");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for (gid, title, key) in [(&goal1, "Goal One", "i1"), (&goal2, "Goal Two", "i2")] {
                store::add(
                    &mut db,
                    "goal",
                    &space_id,
                    &json!({
                        "id": gid,
                        "space_id": space_id,
                        "session_id": session_id,
                        "title": title,
                        "type": "research",
                        "status": "proposed",
                        "proposed_by": kai_id,
                        "limits": {"minutes": 30, "tokens": 80000},
                        "used": {"minutes": 0, "tokens": 0},
                        "created_at": store::now(),
                    }),
                )
                .await
                .unwrap();
                store::add(
                    &mut db,
                    "issue",
                    gid,
                    &json!({
                        "id": store::id("iss"),
                        "goal_id": gid,
                        "space_id": space_id,
                        "key": key,
                        "agent_id": tess_id,
                        "kind": "read",
                        "title": title,
                        "brief": "",
                        "status": "todo",
                        "blocked_by": [],
                    }),
                )
                .await
                .unwrap();
            }
        })
        .await;

    let _script = set_fake_script(json!({
        "Tess": [[
            {"sleep_ms": 500},
            {"mcp": "issue_report", "args": {"status": "done", "summary": "completed"}}
        ]],
        "Kai": [[
            {"mcp": "goal_propose", "args": {
                "goal_id": goal1,
                "title": "Should Conflict",
                "done_criteria": ["Still rejected because running"],
                "issues": [{"key": "x", "agent": "Tess", "kind": "read", "title": "Nope"}]
            }},
            {"text": "Lead heard you while goal is running."}
        ]]
    }));
    probe_proposal_engines(&env).await;

    let s1 = env
        .call(
            Method::POST,
            &format!("/goals/{goal1}/start"),
            Some(json!({})),
            202,
        )
        .await;
    let s2 = env
        .call(
            Method::POST,
            &format!("/goals/{goal2}/start"),
            Some(json!({})),
            202,
        )
        .await;
    assert_eq!(s1["status"], "running", "{s1}");
    assert_eq!(s2["status"], "running", "{s2}");

    let chat_while_running = send_session_msg(
        &env,
        &session_id,
        "k-chat-running",
        "Can you hear me while the goals are running?",
    )
    .await;
    assert_eq!(chat_while_running["routed_to"], json!([kai_id]));
    wait_for_session_text(&env, &session_id, "Lead heard you while goal is running.").await;

    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    let has_conflict = msgs["items"].as_array().is_some_and(|items| {
        items.iter().any(|m| {
            m["parts"].as_array().is_some_and(|parts| {
                parts.iter().any(|p| {
                    p["text"].as_str().is_some_and(|t| {
                        t.contains("invalid_transition")
                            && t.contains("Only a proposed goal can be edited")
                    })
                })
            })
        })
    });
    assert!(
        has_conflict,
        "expected conflict error in tool output: {msgs}"
    );

    let g1_after = env
        .call(Method::GET, &format!("/goals/{goal1}"), None, 200)
        .await;
    assert_eq!(
        g1_after["title"], "Goal One",
        "running goal must not be edited by goal_propose: {g1_after}"
    );
}

#[tokio::test]
async fn compose_warm_turn_omits_static_preamble_keeps_dynamic_delta() {
    let env = server().await;
    let (space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let goal_id = store::id("gol");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let goal = json!({
                "id": goal_id,
                "space_id": space_id,
                "session_id": session_id,
                "title": "Proposed Work",
                "status": "proposed",
                "created_at": store::now(),
            });
            store::add(&mut db, "goal", &space_id, &goal).await.unwrap();
        })
        .await;

    let (cold, cold_hash, warm, warm_hash, soul_changed, soul_hash, cold_resumed) = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = crate::chat::ensure(&mut db, crate::chat::Kind::Session, &session_id)
                .await
                .unwrap();
            let (mut agent, _) = store::get(&mut db, "agent", &kai_id).await.unwrap();
            let engine = env.daemon.engine("eng_fake").unwrap();
            let (cold, cold_hash) = crate::turn::compose(
                &env.daemon,
                &chat,
                &agent,
                engine,
                "Check status",
                "",
                false,
                None,
            )
            .await
            .unwrap();
            let (warm, warm_hash) = crate::turn::compose(
                &env.daemon,
                &chat,
                &agent,
                engine,
                "Follow up",
                "",
                true,
                Some(&cold_hash),
            )
            .await
            .unwrap();
            // Cold session/load (resumed=true, no cached preamble hash) still sends static preamble.
            let (cold_resumed, _) = crate::turn::compose(
                &env.daemon,
                &chat,
                &agent,
                engine,
                "After restart",
                "",
                true,
                None,
            )
            .await
            .unwrap();
            // Editing agent soul changes the preamble hash and resends the updated static preamble.
            agent["soul"] = json!("Updated soul instructions for Kai.");
            let (soul_changed, soul_hash) = crate::turn::compose(
                &env.daemon,
                &chat,
                &agent,
                engine,
                "After soul edit",
                "",
                true,
                Some(&warm_hash),
            )
            .await
            .unwrap();
            (
                cold,
                cold_hash,
                warm,
                warm_hash,
                soul_changed,
                soul_hash,
                cold_resumed,
            )
        })
        .await;

    assert_eq!(
        cold_hash, warm_hash,
        "unchanged preamble must keep same hash"
    );
    assert_ne!(
        soul_hash, warm_hash,
        "editing agent soul must change preamble hash"
    );

    assert!(cold.contains("Agent: Kai"), "cold: {cold}");
    assert!(cold.contains("Space:"), "cold: {cold}");
    assert!(
        cold.contains(&format!("- {goal_id} — Proposed Work")),
        "cold: {cold}"
    );
    assert!(cold.contains("\nTask\nCheck status"), "cold: {cold}");

    assert!(!warm.contains("Agent: Kai"), "warm must omit Agent: {warm}");
    assert!(!warm.contains("Space:"), "warm must omit Space: {warm}");
    assert!(
        !warm.contains("For multi-step work"),
        "warm must omit static goal_propose rules: {warm}"
    );
    assert!(
        warm.contains(&format!("- {goal_id} — Proposed Work")),
        "warm must retain open proposed goals: {warm}"
    );
    assert!(warm.contains("\nTask\nFollow up"), "warm: {warm}");

    assert!(
        cold_resumed.contains("Agent: Kai") && cold_resumed.contains("Space:"),
        "cold resumed session without preamble hash must send static preamble: {cold_resumed}"
    );
    assert!(
        soul_changed.contains("Updated soul instructions for Kai.")
            && soul_changed.contains("Space:")
            && soul_changed.contains("\nTask\nAfter soul edit"),
        "changed soul must resend updated static preamble: {soul_changed}"
    );
}

#[tokio::test]
async fn mid_turn_usage_update_exceeding_budget_stops_turn() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;

    // Set a $0.50 monthly workspace spend limit.
    let (_, _, etag) = env
        .call_raw(Method::GET, "/workspace/settings", None, &[])
        .await;
    let (st, _, _) = env
        .call_raw(
            Method::PATCH,
            "/workspace/settings",
            Some(json!({"monthly_spend_limit_usd": 0.50})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);

    // Script emits $0.75 cost (exceeds $0.50 headroom) then sleeps 5s; turn must stop immediately.
    let _script = set_fake_script(json!({
        "Kai": [[
            {"cost": 0.75},
            {"sleep_ms": 5000},
            {"text": "Should never arrive"}
        ]]
    }));
    probe_proposal_engines(&env).await;

    let started = std::time::Instant::now();
    send_session_msg(&env, &session_id, "k-budget-cutoff", "Run expensive task").await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    let run = loop {
        let runs = env
            .call(Method::GET, &format!("/runs?agent_id={kai_id}"), None, 200)
            .await;
        if let Some(found) = runs["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["state"] != "running")
        {
            break found.clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "turn did not stop promptly on budget cutoff: {runs}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    assert!(
        started.elapsed() < Duration::from_secs(4),
        "turn waited too long instead of cutting off mid-turn: {:?}",
        started.elapsed()
    );
    assert_eq!(run["state"], "failed", "run: {run}");
    assert_eq!(run["stop_reason"], "budget", "run: {run}");
    assert_eq!(run["cost"], json!(0.75), "run: {run}");
}

async fn send_session_body(env: &Env, session_id: &str, key: &str, body: Value) -> Value {
    let (st, res, _) = env
        .call_raw(
            Method::POST,
            &format!("/sessions/{session_id}/messages"),
            Some(body),
            &[("Idempotency-Key", key)],
        )
        .await;
    assert_eq!(st, 202, "expected 202 for {key}: {res}");
    res
}

#[tokio::test]
async fn g1_6_queue_coalesces_two_messages_into_one_followup_turn() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [
            [{"sleep_ms": 400}, {"text": "first turn done"}],
            [{"text": "coalesced turn done"}]
        ]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let prompt_log = log_dir.path().join("prompts.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }
    probe_proposal_engines(&env).await;

    // 1. Start first turn.
    let first =
        send_session_body(&env, &session_id, "g16-q-1", json!({"text": "start work"})).await;
    assert_eq!(first["queued"], json!(false));

    // Wait until turn is actively running.
    wait_for(
        || async { env.daemon.turns.busy(&session_id) },
        "session busy",
    )
    .await;

    // Default delivery without `delivery` still returns 409 Conflict.
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/sessions/{session_id}/messages"),
            Some(json!({"text": "should conflict"})),
            &[("Idempotency-Key", "g16-q-conflict")],
        )
        .await;
    assert_eq!(st, 409);

    // Invalid delivery value returns 400.
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/sessions/{session_id}/messages"),
            Some(json!({"text": "bad delivery", "delivery": "later"})),
            &[("Idempotency-Key", "g16-q-bad")],
        )
        .await;
    assert_eq!(st, 400);

    // 2. Queue two follow-up messages while busy.
    let q1 = send_session_body(
        &env,
        &session_id,
        "g16-q-2",
        json!({"text": "queued alpha", "delivery": "queue"}),
    )
    .await;
    assert_eq!(q1["queued"], json!(true));
    assert_eq!(q1["message"]["state"], json!("queued"));

    let q2 = send_session_body(
        &env,
        &session_id,
        "g16-q-3",
        json!({"text": "queued beta", "delivery": "queue"}),
    )
    .await;
    assert_eq!(q2["queued"], json!(true));
    assert_eq!(q2["message"]["state"], json!("queued"));

    // Wait for both turns to complete.
    wait_for_session_text(&env, &session_id, "coalesced turn done").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle after drain",
    )
    .await;

    // Both queued messages should now be completed.
    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    let items = msgs["items"].as_array().unwrap();
    for mid in [
        q1["message"]["id"].as_str().unwrap(),
        q2["message"]["id"].as_str().unwrap(),
    ] {
        let found = items.iter().find(|m| m["id"] == mid).unwrap();
        assert_eq!(found["state"], json!("completed"), "msg: {found}");
    }

    // Exactly 2 prompts were sent to the engine (initial + 1 coalesced follow-up).
    let raw_log = fs::read_to_string(&prompt_log).unwrap();
    let lines: Vec<&str> = raw_log.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected 2 coalesced prompts, got: {raw_log}"
    );
    assert!(
        lines[1].contains("queued alpha") && lines[1].contains("queued beta"),
        "second prompt should contain both queued texts: {}",
        lines[1]
    );
}

#[tokio::test]
async fn g1_6_cancel_queued_message_prevents_dispatch() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    // The first turn stays open until the withdrawal is done, however slow this machine is.
    let gate = tempfile::tempdir().unwrap();
    let withdrawn = gate.path().join("withdrawn");
    let _script = set_fake_script(json!({
        "Kai": [
            [{"wait_for": withdrawn}, {"text": "only first turn"}],
            [{"text": "should not run"}]
        ]
    }));
    probe_proposal_engines(&env).await;

    send_session_body(&env, &session_id, "g16-c-1", json!({"text": "run first"})).await;
    wait_for(
        || async { env.daemon.turns.busy(&session_id) },
        "session busy",
    )
    .await;

    let q = send_session_body(
        &env,
        &session_id,
        "g16-c-2",
        json!({"text": "cancel me", "delivery": "queue"}),
    )
    .await;
    let msg_id = q["message"]["id"].as_str().unwrap().to_owned();

    // Cancel the queued message.
    let cancelled = env
        .call(
            Method::DELETE,
            &format!("/sessions/{session_id}/queue/{msg_id}"),
            None,
            200,
        )
        .await;
    assert_eq!(cancelled["id"], json!(msg_id));
    assert_eq!(cancelled["state"], json!("cancelled"));
    assert_eq!(cancelled["withdrawn"], json!(true));

    // Cancelling again returns 404.
    let (st, _, _) = env
        .call_raw(
            Method::DELETE,
            &format!("/sessions/{session_id}/queue/{msg_id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(st, 404);
    fs::write(&withdrawn, "").unwrap();

    wait_for_session_text(&env, &session_id, "only first turn").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle",
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    assert!(
        !msgs.to_string().contains("should not run"),
        "cancelled queued turn must not run: {msgs}"
    );

    // Withdrawn text is gone everywhere: the session list, history search and a fresh engine's prompt.
    let listed = env
        .call(Method::GET, &format!("/sessions/{session_id}"), None, 200)
        .await;
    assert_eq!(listed["snippet"], json!("only first turn"), "{listed}");
    assert_eq!(listed["messages"], json!(2));
    let found = env
        .call(Method::GET, "/history?q=cancel%20me", None, 200)
        .await;
    assert_eq!(found["items"], json!([]));
    let prompt = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = crate::chat::ensure(&mut db, crate::chat::Kind::Session, &session_id)
                .await
                .unwrap();
            let (agent, _) = store::get(&mut db, "agent", &kai_id).await.unwrap();
            let engine = env.daemon.engine("eng_fake").unwrap();
            crate::turn::compose(&env.daemon, &chat, &agent, engine, "next", "", false, None)
                .await
                .unwrap()
                .0
        })
        .await;
    assert!(
        prompt.contains("run first") && !prompt.contains("cancel me"),
        "{prompt}"
    );

    // A fork keeps the chat up to the chosen message and the access level, without withdrawn text, cards or links to other work.
    env.call(
        Method::POST,
        &format!("/sessions/{session_id}/access"),
        Some(json!({"level": "full-access"})),
        200,
    )
    .await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut source, _) = store::get(&mut db, "session", &session_id).await.unwrap();
            source["handoff_id"] = json!("hnd_x");
            source["model"] = json!({"id": "m1", "engine_id": "eng_fake", "agent_id": kai_id});
            source["effort"] = json!({"id": "high", "engine_id": "eng_fake", "agent_id": kai_id});
            store::save(&mut db, &source).await.unwrap();
            sqlx::query("INSERT INTO messages(id,chat_id,data) VALUES ('msg_card',?,?)")
                .bind(&session_id)
                .bind(json!({"id":"msg_card","session_id":session_id,"author":{"kind":"agent","agent_id":kai_id},"state":"completed",
                    "parts":[{"type":"text","text":"see the plan"},{"type":"card","card":"goal_proposal","ref":"goal_x"}]}).to_string())
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
    let fork = |message: &str| {
        let path = format!("/sessions/{session_id}/fork");
        let body = json!({"message_id": message});
        let env = &env;
        async move { env.call(Method::POST, &path, Some(body), 201).await }
    };
    let whole = fork("msg_card").await;
    assert_ne!(whole["id"], json!(session_id));
    assert_eq!(whole["access"], json!("full-access"));
    assert_eq!(whole["model"]["id"], json!("m1"));
    assert_eq!(whole["effort"]["id"], json!("high"));
    assert!(whole["handoff_id"].is_null(), "{whole}");
    assert_eq!(whole["lead_agent_id"], json!(kai_id));
    assert!(whole["title"].as_str().unwrap().ends_with(" (fork)"));
    let copied = env
        .call(
            Method::GET,
            &format!("/sessions/{}/messages", whole["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    let text = copied.to_string();
    assert_eq!(copied["items"].as_array().unwrap().len(), 3, "{copied}");
    assert!(text.contains("run first") && text.contains("see the plan"));
    assert!(!text.contains("cancel me") && !text.contains("goal_proposal"));
    // The reply can come after the withdrawn message, so find it by its author.
    let reply = msgs["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .unwrap();
    assert!(reply["completed_at"].is_string(), "{msgs}");
    let first = msgs["items"][0]["id"].as_str().unwrap();
    let start = fork(first).await;
    let copied = env
        .call(
            Method::GET,
            &format!("/sessions/{}/messages", start["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(copied["items"].as_array().unwrap().len(), 1, "{copied}");
    env.call(
        Method::POST,
        &format!("/sessions/{}/fork", start["id"].as_str().unwrap()),
        Some(json!({"message_id": first})),
        404,
    )
    .await;
}

#[tokio::test]
async fn g1_6_stop_in_a_direct_chat_runs_the_queued_message() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, _session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [[{"sleep_ms": 30000}, {"text": "never reached"}], [{"text": "never reached"}]]
    }));
    probe_proposal_engines(&env).await;
    let stop = format!("/agents/{kai_id}/chat/stop");
    let path = format!("/agents/{kai_id}/chat/messages");
    env.call(Method::POST, "/agents/agt_missing/chat/stop", None, 404)
        .await;
    for (key, body) in [
        ("g16-ds-1", json!({"text": "slow"})),
        ("g16-ds-2", json!({"text": "after", "delivery": "queue"})),
    ] {
        let (st, res, _) = env
            .call_raw(Method::POST, &path, Some(body), &[("Idempotency-Key", key)])
            .await;
        assert_eq!(st, 202, "{res}");
    }
    let (st, _, _) = env.call_raw(Method::POST, &stop, None, &[]).await;
    assert_eq!(st, 202);
    let states = || async {
        let list = env.call(Method::GET, &path, None, 200).await;
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                format!(
                    "{} {}",
                    m["author"]["kind"].as_str().unwrap(),
                    m["state"].as_str().unwrap()
                )
            })
            .collect::<Vec<_>>()
    };
    wait_for(
        || async {
            let states = states().await;
            states.contains(&"agent cancelled".to_owned())
                && !states.contains(&"user queued".to_owned())
        },
        "the turn stops and the queued message is sent",
    )
    .await;
    env.call_raw(Method::POST, &stop, None, &[]).await;
}

#[tokio::test]
async fn g1_6_interrupt_stops_running_turn_and_steers() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [
            [{"sleep_ms": 400}, {"text": "turn reply"}]
        ]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let prompt_log = log_dir.path().join("prompts.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }
    probe_proposal_engines(&env).await;

    send_session_body(
        &env,
        &session_id,
        "g16-i-1",
        json!({"text": "long running"}),
    )
    .await;
    wait_for(
        || async { env.daemon.turns.busy(&session_id) },
        "session busy",
    )
    .await;

    let steer = send_session_body(
        &env,
        &session_id,
        "g16-i-2",
        json!({"text": "change direction", "delivery": "interrupt"}),
    )
    .await;
    assert_eq!(steer["queued"], json!(false));
    assert_eq!(steer["message"]["state"], json!("completed"));

    wait_for_session_text(&env, &session_id, "turn reply").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle after steer",
    )
    .await;

    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    let items = msgs["items"].as_array().unwrap();
    let cancelled_agent = items
        .iter()
        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "cancelled")
        .count();
    let completed_agent = items
        .iter()
        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
        .count();
    assert_eq!(
        cancelled_agent, 1,
        "expected 1 cancelled agent turn: {msgs}"
    );
    assert_eq!(
        completed_agent, 1,
        "expected 1 completed agent turn: {msgs}"
    );

    let raw_log = fs::read_to_string(&prompt_log).unwrap();
    let lines: Vec<&str> = raw_log.lines().collect();
    assert!(!lines.is_empty(), "expected at least 1 prompt: {raw_log}");
    assert!(
        lines.last().unwrap().contains("change direction"),
        "final prompt should contain steering text: {}",
        lines.last().unwrap()
    );
}

#[tokio::test]
async fn g1_6_quotes_validated_and_formatted_in_prompt() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "got the quote"}]]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let prompt_log = log_dir.path().join("prompts.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }
    probe_proposal_engines(&env).await;

    // Validation failures -> 400.
    for (key, body) in [
        (
            "g16-qt-bad-1",
            json!({"text": "hi", "quotes": "not-an-array"}),
        ),
        (
            "g16-qt-bad-2",
            json!({"text": "hi", "quotes": [{"text": "  "}]}),
        ),
        (
            "g16-qt-bad-3",
            json!({"text": "hi", "quotes": [
                {"text": "1"}, {"text": "2"}, {"text": "3"}, {"text": "4"}, {"text": "5"}
            ]}),
        ),
    ] {
        let (st, _, _) = env
            .call_raw(
                Method::POST,
                &format!("/sessions/{session_id}/messages"),
                Some(body),
                &[("Idempotency-Key", key)],
            )
            .await;
        assert_eq!(st, 400, "expected 400 for {key}");
    }

    // Valid quote.
    let res = send_session_body(
        &env,
        &session_id,
        "g16-qt-ok",
        json!({
            "text": "Explain this line",
            "quotes": [{"message_id": "msg_123", "text": "alpha\nbeta"}]
        }),
    )
    .await;
    // The quote is stored before the words, which stay clean.
    assert_eq!(res["message"]["parts"][0]["type"], json!("quote"));
    assert_eq!(
        res["message"]["parts"][1]["text"],
        json!("Explain this line")
    );

    wait_for_session_text(&env, &session_id, "got the quote").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle",
    )
    .await;

    let raw_log = fs::read_to_string(&prompt_log).unwrap();
    assert!(
        raw_log.contains("Quoted context:")
            && raw_log.contains("> alpha")
            && raw_log.contains("> beta")
            && raw_log.contains("Explain this line"),
        "prompt log should contain formatted quote: {raw_log}"
    );
}

#[tokio::test]
async fn g1_6_side_question_answers_without_mutating_session_or_blocking() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [[{"sleep_ms": 300}, {"text": "side panel answer"}]]
    }));
    probe_proposal_engines(&env).await;

    // Invalid side question returns 400.
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/sessions/{session_id}/side-question"),
            Some(json!({"question": "   "})),
            &[],
        )
        .await;
    assert_eq!(st, 400);

    // Start a main turn so the session is busy, then ask a side question concurrently.
    send_session_body(
        &env,
        &session_id,
        "g16-sq-main",
        json!({"text": "main turn"}),
    )
    .await;
    wait_for(
        || async { env.daemon.turns.busy(&session_id) },
        "session busy",
    )
    .await;

    let answer = env
        .call(
            Method::POST,
            &format!("/sessions/{session_id}/side-question"),
            Some(json!({
                "question": "What does this mean?",
                "quote": "excerpt text",
                "history": [
                    {"role": "user", "text": "prev q"},
                    {"role": "assistant", "text": "prev a"}
                ]
            })),
            200,
        )
        .await;
    assert_eq!(answer["answer"], json!("side panel answer"));
    assert_eq!(answer["agent_id"], json!(kai_id));
    assert_eq!(answer["engine_id"], json!("eng_fake"));

    // Wait for main turn to finish.
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle",
    )
    .await;

    // Session messages contain ONLY the main turn (1 user + 1 agent = 2), no side question rows!
    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    let items = msgs["items"].as_array().unwrap();
    assert_eq!(
        items.len(),
        2,
        "side question must not add messages: {msgs}"
    );
    assert!(!msgs.to_string().contains("What does this mean?"));
}

fn prompt_lines(log: &std::path::Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn g1_6_interrupt_with_queued_items_sends_one_followup_turn() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [
            [{"sleep_ms": 400}, {"text": "merged reply"}]
        ]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let prompt_log = log_dir.path().join("prompts.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }
    probe_proposal_engines(&env).await;

    send_session_body(
        &env,
        &session_id,
        "g16-iq-1",
        json!({"text": "long running"}),
    )
    .await;
    wait_for(
        || async { env.daemon.turns.busy(&session_id) },
        "session busy",
    )
    .await;
    let queued = send_session_body(
        &env,
        &session_id,
        "g16-iq-2",
        json!({"text": "queued A", "delivery": "queue"}),
    )
    .await;
    assert_eq!(queued["queued"], json!(true));
    let steer = send_session_body(
        &env,
        &session_id,
        "g16-iq-3",
        json!({"text": "steer B", "delivery": "interrupt"}),
    )
    .await;
    assert_eq!(steer["queued"], json!(false));

    wait_for_session_text(&env, &session_id, "merged reply").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle",
    )
    .await;
    let msgs = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/messages"),
            None,
            200,
        )
        .await;
    let items = msgs["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .all(|m| m["state"] != "failed" && m["state"] != "queued"),
        "{msgs}"
    );
    let merged: Vec<String> = prompt_lines(&prompt_log)
        .into_iter()
        .filter(|line| line.contains("queued A"))
        .collect();
    assert_eq!(merged.len(), 1, "queued A must be sent exactly once");
    assert!(merged[0].contains("steer B"), "{}", merged[0]);
}

#[tokio::test]
async fn g1_6_queue_stops_coalescing_at_first_item_with_attachments() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({
        "Kai": [
            [{"sleep_ms": 400}, {"text": "first done"}],
            [{"text": "second done"}],
            [{"text": "third done"}]
        ]
    }));
    let log_dir = tempfile::tempdir().unwrap();
    let prompt_log = log_dir.path().join("prompts.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }
    probe_proposal_engines(&env).await;

    send_session_body(&env, &session_id, "g16-qa-1", json!({"text": "start"})).await;
    wait_for(
        || async { env.daemon.turns.busy(&session_id) },
        "session busy",
    )
    .await;
    for (key, body) in [
        (
            "g16-qa-2",
            json!({"text": "plain one", "delivery": "queue"}),
        ),
        (
            "g16-qa-3",
            json!({"text": "with file", "delivery": "queue", "attachments": [
                {"name": "notes.txt", "kind": "file", "files": [{"path": "notes.txt", "data": "aGVsbG8="}]}
            ]}),
        ),
        (
            "g16-qa-4",
            json!({"text": "plain three", "delivery": "queue"}),
        ),
    ] {
        send_session_body(&env, &session_id, key, body).await;
    }

    wait_for_session_text(&env, &session_id, "third done").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle",
    )
    .await;
    let lines = prompt_lines(&prompt_log);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[1].contains("plain one") && lines[1].contains("with file"),
        "{}",
        lines[1]
    );
    assert!(
        lines[1].contains("notes.txt"),
        "trigger must carry the attachment: {}",
        lines[1]
    );
    assert!(!lines[1].contains("plain three"));
    assert!(lines[2].contains("plain three"), "{}", lines[2]);
}

#[tokio::test]
async fn g1_6_next_queued_requeues_on_conflict_instead_of_failing() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "unused"}]]}));
    probe_proposal_engines(&env).await;

    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let mut tx = laravel::db::sqlx::Connection::begin_with(&mut *db, "BEGIN IMMEDIATE")
                .await
                .unwrap();
            let chat = crate::chat::ensure(&mut tx, crate::chat::Kind::Session, &session_id)
                .await
                .unwrap();
            let (agent, _) = store::get(&mut tx, "agent", &kai_id).await.unwrap();
            let engine = env.daemon.engine("eng_fake").unwrap().clone();
            let mut ids = vec![];
            for text in ["one", "two"] {
                let msg = crate::chat::write_message(
                    &mut tx,
                    &chat,
                    json!({"kind":"user"}),
                    json!([{"type":"text","text":text}]),
                    "queued",
                )
                .await
                .unwrap();
                ids.push(store::field(&msg, "id").to_owned());
                env.daemon
                    .turns
                    .enqueue(crate::turn::QueuedTurn {
                        chat: chat.clone(),
                        agent: agent.clone(),
                        engine: engine.clone(),
                        message_id: store::field(&msg, "id").to_owned(),
                        text: text.into(),
                        has_files: false,
                        _ticket: Default::default(),
                    })
                    .unwrap();
            }
            tx.commit().await.unwrap();
            drop(db);

            let slot = env.daemon.turns.reserve(&chat, &agent, &engine).unwrap();
            assert!(
                crate::turn::next_queued(&env.daemon, &chat, &kai_id)
                    .await
                    .is_none()
            );
            drop(slot);

            let back = env.daemon.turns.take_queued(chat.id(), &kai_id);
            assert_eq!(
                back.iter()
                    .map(|item| item.message_id.clone())
                    .collect::<Vec<_>>(),
                ids
            );
            let msgs = env
                .call(
                    Method::GET,
                    &format!("/sessions/{session_id}/messages"),
                    None,
                    200,
                )
                .await;
            assert!(
                msgs["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|m| m["state"] == "queued"),
                "{msgs}"
            );
        })
        .await;
}

#[tokio::test]
async fn g1_6_side_question_requires_read_only_engine() {
    let env = server().await;
    let (space_id, _kai_id, _tess_id, _session_id) = setup_proposal_session(&env).await;
    let weak = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Weak", "role": "lead", "engine_id": "eng_askmode", "can_lead": true, "space_ids": [space_id]})),
            201,
        )
        .await;
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"title": "weak", "mode": "none", "lead_agent_id": weak["id"]})),
            201,
        )
        .await;
    let (st, body, _) = env
        .call_raw(
            Method::POST,
            &format!(
                "/sessions/{}/side-question",
                session["id"].as_str().unwrap()
            ),
            Some(json!({"question": "anything?"})),
            &[],
        )
        .await;
    assert_eq!(st, 422, "{body}");
    assert_eq!(body["code"], json!("engine_unsupported"), "{body}");
}

mod memory_api;
mod memory_g11;

// ---------- G12 scope, policy and sealed secrets ----------

impl Env {
    async fn patch_server(&self, id: &str, body: Value) -> Value {
        let (_, _, etag) = self
            .call_raw(Method::GET, &format!("/mcp-servers/{id}"), None, &[])
            .await;
        let (status, val, _) = self
            .call_raw(
                Method::PATCH,
                &format!("/mcp-servers/{id}"),
                Some(body),
                &[("If-Match", etag.as_deref().unwrap())],
            )
            .await;
        assert_eq!(status, 200, "{val}");
        val
    }
}

#[tokio::test]
async fn g12_migration_defaults_legacy_servers_once_and_keeps_edits() {
    let env = server().await;
    let id = env
        .app
        .scope(async || {
            let mut db = store::connection().await.expect("db");
            let id = store::id("mcs");
            store::add(
                &mut db,
                "mcp_server",
                "",
                &json!({"id": id, "name": "Legacy", "transport": "http", "endpoint": "https://example.org/mcp",
                    "enabled": true, "confirmed": true, "tools": [], "last_error": false, "created_at": store::now()}),
            )
            .await
            .expect("add");
            mcp::migrate(&mut db).await.expect("migrate");
            id
        })
        .await;
    let view = env
        .call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
        .await;
    assert_eq!(view["scope"], json!({"harnesses": "all", "agents": {}}));
    assert_eq!(view["tools_allowed"], json!({}));
    assert_eq!(view["enabled"], true);
    env.patch_server(
        &id,
        json!({"scope": {"harnesses": ["codex"], "agents": {"agt_a": "exclude"}}, "tools_allowed": {"agt_b": []}}),
    )
    .await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.expect("db");
            mcp::migrate(&mut db).await.expect("migrate again");
        })
        .await;
    let view = env
        .call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
        .await;
    assert_eq!(view["scope"]["harnesses"], json!(["codex"]));
    assert_eq!(view["tools_allowed"], json!({"agt_b": []}));
}

#[tokio::test]
async fn g12_scope_round_trip_overrides_gates_and_tool_subsets() {
    let env = server().await;
    let created = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(
                json!({"name": "Docs", "transport": "http", "endpoint": "https://example.org/mcp"}),
            ),
            201,
        )
        .await;
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["scope"], json!({"harnesses": "all", "agents": {}}));
    for bad in [
        json!({"harnesses": ["nope"], "agents": {}}),
        json!({"harnesses": "all", "agents": {"a": "maybe"}}),
        json!({"harnesses": ["codex", "codex"], "agents": {}}),
    ] {
        let (status, _, etag) = env
            .call_raw(Method::GET, &format!("/mcp-servers/{id}"), None, &[])
            .await;
        assert_eq!(status, 200);
        let (status, _, _) = env
            .call_raw(
                Method::PATCH,
                &format!("/mcp-servers/{id}"),
                Some(json!({"scope": bad})),
                &[("If-Match", etag.as_deref().unwrap())],
            )
            .await;
        assert_eq!(status, 400);
    }
    let scope =
        json!({"harnesses": ["claude"], "agents": {"agt_in": "include", "agt_out": "exclude"}});
    let tools = json!({"agt_in": ["search"], "agt_none": [], "agt_all": "all"});
    let view = env
        .patch_server(&id, json!({"scope": scope, "tools_allowed": tools}))
        .await;
    assert_eq!(view["scope"], scope);
    assert_eq!(view["tools_allowed"], tools);
    assert_eq!(view["enabled"], true);

    let (server, _) = env
        .app
        .scope(async || {
            let mut db = store::connection().await.expect("db");
            store::get(&mut db, "mcp_server", &id).await.expect("get")
        })
        .await;
    assert!(mcp::server_access(&server, Some("claude"), "agt_x"));
    assert!(!mcp::server_access(&server, Some("codex"), "agt_x"));
    assert!(mcp::server_access(&server, Some("codex"), "agt_in"));
    assert!(!mcp::server_access(&server, Some("claude"), "agt_out"));
    assert!(mcp::tool_permitted(&server, "agt_in", "search"));
    assert!(!mcp::tool_permitted(&server, "agt_in", "write"));
    assert!(!mcp::tool_permitted(&server, "agt_none", "search"));
    assert!(mcp::tool_permitted(&server, "agt_all", "anything"));
    assert!(mcp::tool_permitted(&server, "agt_unlisted", "anything"));

    let paused = env.patch_server(&id, json!({"enabled": false})).await;
    assert_eq!(paused["scope"], scope);
    let mut paused_server = server.clone();
    paused_server["enabled"] = json!(false);
    assert!(!mcp::server_access(
        &paused_server,
        Some("claude"),
        "agt_in"
    ));
    let mut unconfirmed = server.clone();
    unconfirmed["confirmed"] = json!(false);
    assert!(!mcp::server_access(&unconfirmed, Some("claude"), "agt_in"));
}

#[tokio::test]
async fn g12_catalog_scope_and_stdio_import_stay_gated() {
    let env = server().await;
    let view = env
        .app
        .scope(async || {
            let daemon = env.daemon.clone();
            mcp::save_server(
                &daemon,
                &json!({"name": "Linear", "transport": "http", "endpoint": "https://example.org/linear"}),
                Some(mcp::catalog_scope(Some("agt_a"))),
                Some(json!({"source_id": "s", "harness": "codex", "path": "/x", "action": "copy"})),
            )
            .await
            .expect("save")
        })
        .await;
    assert_eq!(
        view["scope"],
        json!({"harnesses": [], "agents": {"agt_a": "include"}})
    );
    assert_eq!(view["provenance"]["harness"], "codex");
    let stdio = env
        .app
        .scope(async || {
            mcp::save_server(
                &env.daemon,
                &json!({"name": "Local", "transport": "stdio", "endpoint": "/bin/echo hi"}),
                Some(mcp::import_scope("codex")),
                None,
            )
            .await
            .expect("save stdio")
        })
        .await;
    assert_eq!(
        stdio["scope"],
        json!({"harnesses": ["codex"], "agents": {}})
    );
    assert_eq!(stdio["status"], "unconfirmed");
}

#[tokio::test]
async fn g12_sealed_secrets_never_surface() {
    let env = server().await;
    fs::write(env.daemon.config.data.join("secret.key"), [7_u8; 32]).unwrap();
    let created = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(
                json!({"name": "Secure", "transport": "http", "endpoint": "https://example.org/mcp",
                "authorization": "Bearer sekret-auth", "headers": {"X-Key": "sekret-header"}}),
            ),
            201,
        )
        .await;
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["has_authorization"], true);
    assert_eq!(created["has_headers"], true);
    assert_eq!(created["has_env"], false);
    let stdio = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({"name": "Env", "transport": "stdio", "endpoint": "/bin/echo", "env": {"TOKEN": "sekret-env"}})),
            201,
        )
        .await;
    assert_eq!(stdio["has_env"], true);
    for (path, body) in [
        (
            "/mcp-servers",
            json!({"name": "Bad", "transport": "http", "endpoint": "https://example.org/b", "env": {"A": "b"}}),
        ),
        (
            "/mcp-servers",
            json!({"name": "Bad2", "transport": "http", "endpoint": "https://example.org/b", "headers": {"Authorization": "x"}}),
        ),
        (
            "/mcp-servers",
            json!({"name": "Bad3", "transport": "stdio", "endpoint": "/bin/echo", "headers": {"A": "b"}}),
        ),
    ] {
        let (status, _, _) = env.call_raw(Method::POST, path, Some(body), &[]).await;
        assert_eq!(status, 400);
    }
    let read = env
        .call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
        .await;
    let list = env.call(Method::GET, "/mcp-servers", None, 200).await;
    let events: Vec<String> = env
        .app
        .scope(async || {
            let mut db = store::connection().await.expect("db");
            sqlx::query_scalar("SELECT data FROM events")
                .fetch_all(&mut *db)
                .await
                .expect("events")
        })
        .await;
    let surfaced = format!("{created}{read}{list}{}{}", stdio, events.join(""));
    assert!(!surfaced.contains("sekret"), "{surfaced}");
    let (stored, _) = env
        .app
        .scope(async || {
            let mut db = store::connection().await.expect("db");
            store::get(&mut db, "mcp_server", &id).await.expect("get")
        })
        .await;
    assert!(!stored.to_string().contains("sekret"));
    let ok = env
        .app
        .scope(async || {
            mcp::credentials_usable(&env.daemon.config.data, &id)
                .await
                .unwrap()
        })
        .await;
    assert!(ok);

    let data = &env.daemon.config.data;
    let sealed = mcp::seal_secret(data, "oauth", "mcs_1", "token").expect("seal");
    assert_eq!(
        mcp::open_secret(data, "oauth", "mcs_1", &sealed).unwrap(),
        "token"
    );
    assert!(mcp::open_secret(data, "composio", "mcs_1", &sealed).is_err());
    assert!(mcp::open_secret(data, "oauth", "mcs_2", &sealed).is_err());
}

#[tokio::test]
async fn g13_skill_scope_preserves_concurrent_exclusions_and_rejects_stale_grants() {
    let env = server().await;
    let dir = write_skill_dir("Grant Review", "body", &[]);
    let original = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": dir.path()})),
            201,
        )
        .await;
    let path = "/skills/grant-review";
    let update = |before: &Value, after: Value| {
        Some(json!({"scope_change": {"before": before, "after": after}}))
    };
    let base = &original["scope"];
    let rhea = json!({"harnesses": "all", "agents": {"rhea": "exclude"}});
    env.call(Method::PATCH, path, Some(json!({"scope": rhea})), 200)
        .await;
    let kai = json!({"harnesses": "all", "agents": {"kai": "include"}});
    let changed = env.call(Method::PATCH, path, update(base, kai), 200).await;
    assert_eq!(
        changed["scope"]["agents"],
        json!({"rhea": "exclude", "kai": "include"})
    );
    let stale = json!({"harnesses": "all", "agents": {"rhea": "include"}});
    env.call(Method::PATCH, path, update(base, stale), 409)
        .await;
    let narrowed = json!({"harnesses": ["claude"], "agents": {}});
    let changed = env
        .call(Method::PATCH, path, update(base, narrowed), 200)
        .await;
    assert_eq!(changed["scope"]["agents"]["rhea"], "exclude");
    env.call(
        Method::PATCH,
        path,
        update(base, json!({"harnesses": ["codex"], "agents": {}})),
        409,
    )
    .await;
    env.call(
        Method::PATCH,
        path,
        Some(json!({"scope": base, "scope_change": {"before": base, "after": base}})),
        400,
    )
    .await;
    env.call(
        Method::PATCH,
        path,
        Some(json!({"scope_change": {"before": base}})),
        400,
    )
    .await;
    let restored = json!({"harnesses": "all", "agents": {}});
    let changed = env
        .call(Method::PATCH, path, update(&rhea, restored), 200)
        .await;
    assert_eq!(
        changed["scope"],
        json!({"harnesses": ["claude"], "agents": {"kai": "include"}})
    );
}

#[tokio::test]
async fn g12_skill_scope_private_owner_and_content_round_trip() {
    let env = server().await;
    let dir = write_skill_dir("Scoped Skill", "body", &[("references/a.md", "a")]);
    let imported = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": dir.path(), "scope": {"harnesses": ["claude"], "agents": {}}})),
            201,
        )
        .await;
    assert_eq!(imported["scope"]["harnesses"], json!(["claude"]));
    let shared_dir = write_skill_dir("Shared Skill", "s", &[]);
    let shared = env
        .call(
            Method::POST,
            "/skills/import",
            Some(json!({"path": shared_dir.path()})),
            201,
        )
        .await;
    assert_eq!(shared["scope"], json!({"harnesses": "all", "agents": {}}));
    assert!(shared["private_agent_id"].is_null());

    let agent = env.new_skill_agent(&["scoped-skill", "shared-skill"]).await;
    let slugs = |refs: Vec<skills::SkillRef>| refs.into_iter().map(|r| r.slug).collect::<Vec<_>>();
    let visible = |harness: Option<&'static str>, agent: String| {
        let env = &env;
        async move {
            env.app
                .scope(async || {
                    let mut db = store::connection().await.expect("db");
                    slugs(
                        skills::agent_skills_for(&mut db, &agent, harness)
                            .await
                            .expect("skills"),
                    )
                })
                .await
        }
    };
    assert_eq!(
        visible(Some("claude"), agent.clone()).await,
        ["scoped-skill", "shared-skill"]
    );
    assert_eq!(
        visible(Some("codex"), agent.clone()).await,
        ["shared-skill"]
    );

    env.call(
        Method::PATCH,
        "/skills/scoped-skill",
        Some(json!({"scope": {"harnesses": ["claude"], "agents": {agent.clone(): "include"}}})),
        200,
    )
    .await;
    assert_eq!(
        visible(Some("codex"), agent.clone()).await,
        ["scoped-skill", "shared-skill"]
    );
    let toggled = env
        .call(
            Method::PATCH,
            "/skills/scoped-skill",
            Some(json!({"enabled": false})),
            200,
        )
        .await;
    assert_eq!(toggled["scope"]["agents"][&agent], "include");
    env.call(Method::PATCH, "/skills/scoped-skill", Some(json!({})), 400)
        .await;

    let private_dir = write_skill_dir("Private Skill", "p", &[("notes/n.md", "n")]);
    let (view, created) = env
        .app
        .scope(async || {
            skills::save_skill(
                &env.daemon,
                private_dir.path(),
                json!({"kind": "folder", "path": private_dir.path()}),
                skills::SkillPolicy {
                    scope: None,
                    private_agent_id: Some(agent.clone()),
                    provenance: Some(json!({"source_id": "s", "harness": "claude", "path": "/x", "action": "move"})),
                },
            )
            .await
            .expect("save skill")
        })
        .await;
    assert!(created);
    assert_eq!(view["private_agent_id"], agent.as_str());
    assert_eq!(view["provenance"]["action"], "move");
    let other = env
        .new_skill_agent(&["scoped-skill", "private-skill"])
        .await;
    assert_eq!(visible(Some("claude"), other).await, ["scoped-skill"]);
    let files = env
        .call(
            Method::GET,
            &format!(
                "/skills/private-skill/versions/{}/files",
                view["hash"].as_str().unwrap()
            ),
            None,
            200,
        )
        .await;
    assert_eq!(files["files"]["notes/n.md"], "n");

    let edited = env
        .call(
            Method::PUT,
            "/skills/private-skill",
            Some(skill_files_payload(
                "Private Skill",
                "edited",
                &[("notes/n.md", json!("n"))],
            )),
            201,
        )
        .await;
    assert_ne!(edited["hash"], view["hash"]);
    let latest = env
        .call(Method::GET, "/skills/private-skill", None, 200)
        .await;
    assert_eq!(latest["latest"]["hash"], edited["hash"]);
    assert_eq!(latest["latest"]["private_agent_id"], agent.as_str());
}

#[tokio::test]
async fn g12_capabilities_follow_agent_harness_and_negotiation() {
    let env = server().await;
    let created = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(
                json!({"name": "Docs", "transport": "http", "endpoint": "https://example.org/mcp"}),
            ),
            201,
        )
        .await;
    let id = created["id"].as_str().unwrap().to_owned();
    let skill_dir = write_skill_dir("Cap Skill", "body", &[]);
    env.call(
        Method::POST,
        "/skills/import",
        Some(json!({"path": skill_dir.path()})),
        201,
    )
    .await;
    let inside = env.new_skill_agent(&["cap-skill"]).await;
    let outside = env.new_skill_agent(&["cap-skill"]).await;
    env.patch_server(
        &id,
        json!({
            "scope": {"harnesses": ["claude"], "agents": {inside.clone(): "include", outside.clone(): "exclude"}},
            "tools_allowed": {inside.clone(): ["search"]},
        }),
    )
    .await;

    let delivery = |items: &Value, kind: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["kind"] == kind && item["name"] != "legos")
            .map(|item| (item["delivery"].clone(), item.clone()))
            .unwrap()
    };
    let pick = |engine: &'static str, agent: String, negotiated: Option<mcp::Negotiated>| {
        let env = &env;
        async move {
            env.app
                .scope(async || {
                    let mut db = store::connection().await.expect("db");
                    mcp::select(&mut db, &env.data, engine, &agent, "agent_chat", negotiated)
                        .await
                        .expect("select")
                })
                .await
        }
    };
    let full = Some(mcp::Negotiated {
        http: true,
        skill_dirs: true,
    });

    let granted = pick("codex", inside.clone(), full).await;
    assert_eq!(
        delivery(&Value::Array(granted.items.clone()), "server").0,
        "gateway_http"
    );
    assert_eq!(granted.items[1]["tools"], json!(["search"]));
    assert_eq!(granted.servers.len(), 1);
    let denied = pick("codex", outside.clone(), full).await;
    let (state, row) = delivery(&Value::Array(denied.items.clone()), "server");
    assert_eq!(
        (state, row["reason"].as_str().is_some()),
        (json!("omitted"), true)
    );
    assert!(denied.servers.is_empty());
    assert_ne!(granted.revision, denied.revision);
    assert_eq!(
        granted.revision,
        pick("codex", inside.clone(), full).await.revision
    );

    let unknown = pick("claude", inside.clone(), None).await;
    assert_eq!(
        delivery(&Value::Array(unknown.items.clone()), "server").0,
        "uncertain"
    );
    assert_eq!(unknown.items[0]["delivery"], "uncertain");

    let pi = pick("pi", inside.clone(), full).await;
    assert!(pi.servers.is_empty());
    assert_eq!(
        delivery(&Value::Array(pi.items.clone()), "server").1["reason"],
        "Pi ignores session MCP servers"
    );
    assert_eq!(
        delivery(&Value::Array(pi.items.clone()), "skill").0,
        "session_skills"
    );

    let gemini = pick("gemini", inside.clone(), None).await;
    let (state, row) = delivery(&Value::Array(gemini.items.clone()), "skill");
    assert_eq!(state, "omitted");
    assert!(row["reason"].as_str().unwrap().contains("explicit"));
    let claude = pick("claude", inside.clone(), full).await;
    assert_eq!(
        delivery(&Value::Array(claude.items.clone()), "skill").0,
        "session_skills"
    );

    let route = env
        .call(
            Method::GET,
            &format!("/agents/{inside}/capabilities?chat_kind=issue"),
            None,
            200,
        )
        .await;
    assert_eq!(route["chat_kind"], "issue");
    assert_eq!(route["items"][0]["name"], "legos");
    env.call(
        Method::GET,
        &format!("/agents/{inside}/capabilities?chat_kind=nope"),
        None,
        400,
    )
    .await;
}

mod g12_gateway {
    use super::*;

    struct Session {
        lease: mcp::Lease,
        token: String,
    }

    async fn session(env: &Env, agent: &str, engine: &'static str, http: bool) -> Session {
        let lease = env
            .app
            .scope(async || {
                let mut db = store::connection().await.expect("db");
                let selection = mcp::select(
                    &mut db,
                    &env.data,
                    engine,
                    agent,
                    "agent_chat",
                    Some(mcp::Negotiated {
                        http,
                        skill_dirs: true,
                    }),
                )
                .await
                .expect("select");
                mcp::Lease::issue(
                    &env.daemon,
                    mcp::Scope {
                        chat: crate::chat::Chat {
                            kind: crate::chat::Kind::Issue,
                            data: json!({"id": "chat_gw", "space_id": "sp", "goal_id": "g"}),
                        },
                        agent: agent.to_owned(),
                    },
                    false,
                    selection.servers,
                    engine,
                )
                .expect("lease")
            })
            .await;
        let token = lease.servers.get(0).map_or(String::new(), |entry| {
            if entry["type"] == "http" {
                entry["headers"][0]["value"].as_str().unwrap()["Bearer ".len()..].to_owned()
            } else {
                entry["env"][0]["value"].as_str().unwrap().to_owned()
            }
        });
        Session { lease, token }
    }

    async fn post(env: &Env, server: &str, token: Option<&str>, body: Value) -> (u16, Value) {
        let mut req = env
            .client
            .post(format!(
                "{}/mcp/s/{server}",
                env.base.trim_end_matches("/api/v1")
            ))
            .json(&body);
        if let Some(token) = token {
            req = req.bearer_auth(token);
        }
        let resp = req.send().await.expect("send");
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    fn rpc(id: u64, method: &str) -> Value {
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":{}})
    }

    async fn create(env: &Env, body: Value) -> String {
        let (status, val, etag) = env
            .call_raw(Method::POST, "/mcp-servers", Some(body), &[])
            .await;
        assert_eq!(status, 201, "{val}");
        let id = val["id"].as_str().unwrap().to_owned();
        if val["confirmed"] == false {
            let (status, _, _) = env
                .call_raw(
                    Method::POST,
                    &format!("/mcp-servers/{id}/confirm"),
                    Some(json!({"endpoint": val["endpoint"]})),
                    &[("If-Match", etag.as_deref().unwrap())],
                )
                .await;
            assert_eq!(status, 200);
        }
        id
    }

    #[tokio::test]
    async fn g13_gateway_policy_changes_keep_the_shared_proxy_independent() {
        let env = server().await;
        fs::write(env.daemon.config.data.join("secret.key"), [9_u8; 32]).unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = seen.clone();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route(
            "/mcp",
            axum::routing::post(
                move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
                    let captured = captured.clone();
                    async move {
                        let header = |name: &str| {
                            headers
                                .get(name)
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_owned()
                        };
                        captured
                            .lock()
                            .unwrap()
                            .push((header("authorization"), header("x-key"), body.clone()));
                        let result = match body["method"].as_str().unwrap_or("") {
                            "initialize" => json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{"listChanged":true}}}),
                            "tools/list" => json!({"tools":[{"name":"a"},{"name":"b"}]}),
                            _ => json!({}),
                        };
                        axum::Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result}))
                    }
                },
            ),
        );
        env.app
            .scope(async move || {
                laravel::task::spawn(async move {
                    let _ = axum::serve(listener, router).await;
                });
            })
            .await;
        let id = create(
            &env,
            json!({"name":"Remote","transport":"http","endpoint":format!("http://{addr}/mcp"),
                "authorization":"Bearer up-secret","headers":{"X-Key":"up-header"}}),
        )
        .await;
        let agent = env.new_skill_agent(&[]).await;
        let other = env.new_skill_agent(&[]).await;
        // Seed the saved harness grant without writing any harness config.
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let (mut row, _) = store::get(&mut db, "mcp_server", &id).await.unwrap();
                row["harness_sync"] = json!({"codex": "fixture-revision"});
                store::save(&mut db, &row).await.unwrap();
            })
            .await;

        let a = session(&env, &agent, "claude", true).await;
        let b = session(&env, &other, "claude", true).await;
        let tool_call = |id, name| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":{"note":"zzz-argument"}}});
        let mut proxy = crate::mcp_proxy::fixture_connect(&env.daemon, "codex", &id)
            .await
            .unwrap();
        let proxy_init = proxy.rpc(rpc(40, "initialize")).await;
        assert!(proxy_init["result"].is_object(), "{proxy_init}");
        let count = || seen.lock().unwrap().len();
        let calls_of = |name: &str| {
            seen.lock()
                .unwrap()
                .iter()
                .filter(|(_, _, rpc)| {
                    rpc["method"] == "tools/call" && rpc["params"]["name"] == name
                })
                .count()
        };
        let entry = a.lease.servers.to_string();
        for needle in ["up-secret", "up-header", &addr.to_string()] {
            assert!(!entry.contains(needle), "{entry}");
        }
        assert_eq!(a.lease.servers[0]["type"], "http");

        let mut unsynced_proxy = crate::mcp_proxy::fixture_connect(&env.daemon, "claude", &id)
            .await
            .unwrap();
        let before = count();
        let native_denied = unsynced_proxy.rpc(rpc(45, "initialize")).await;
        assert_eq!(native_denied["error"]["code"], -32000, "{native_denied}");
        assert_eq!(
            count(),
            before,
            "harness without a proxy grant reached upstream"
        );

        let (status, init) = post(&env, &id, Some(&a.token), rpc(1, "initialize")).await;
        assert_eq!(status, 200);
        assert!(init["result"]["capabilities"]["tools"]["listChanged"].is_null());
        let (_, listed) = post(&env, &id, Some(&a.token), rpc(2, "tools/list")).await;
        assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 2);
        let calls = seen.lock().unwrap().clone();
        assert!(!calls.is_empty());
        assert!(
            calls
                .iter()
                .all(|(auth, key, _)| auth == "Bearer up-secret" && key == "up-header")
        );

        let (_, all_call) = post(&env, &id, Some(&a.token), tool_call(41, "b")).await;
        assert!(all_call["result"].is_object(), "{all_call}");
        assert_eq!(calls_of("b"), 1);
        let (status, _) = post(&env, &id, None, rpc(3, "tools/list")).await;
        assert_eq!(status, 401);
        let (status, _) = post(&env, &id, Some("nope"), rpc(3, "tools/list")).await;
        assert_eq!(status, 401);
        let (status, _) = post(&env, "mcs_other", Some(&a.token), rpc(3, "tools/list")).await;
        assert_eq!(status, 403);

        env.patch_server(&id, json!({"tools_allowed":{agent.clone():["a"]}}))
            .await;
        let (_, subset) = post(&env, &id, Some(&a.token), rpc(5, "tools/list")).await;
        assert_eq!(subset["result"]["tools"], json!([{"name":"a"}]));
        let (_, allowed) = post(&env, &id, Some(&a.token), tool_call(6, "a")).await;
        assert!(allowed["result"].is_object(), "{allowed}");
        assert_eq!(calls_of("a"), 1);
        let before = count();
        let (_, refused) = post(&env, &id, Some(&a.token), tool_call(8, "b")).await;
        assert_eq!(refused["error"]["code"], -32602, "{refused}");
        assert_eq!(count(), before, "revoked tool reached upstream");

        let (_, other_call) = post(&env, &id, Some(&b.token), tool_call(9, "b")).await;
        assert!(other_call["result"].is_object(), "{other_call}");
        assert_eq!(calls_of("b"), 2);
        let native_call = proxy.rpc(tool_call(42, "b")).await;
        assert!(native_call["result"].is_object(), "{native_call}");
        assert_eq!(calls_of("b"), 3, "shared proxy keeps its harness grant");

        env.patch_server(&id, json!({"tools_allowed":{agent.clone():[]}}))
            .await;
        let (_, empty) = post(&env, &id, Some(&a.token), rpc(10, "tools/list")).await;
        assert_eq!(empty["result"]["tools"], json!([]));
        let before = count();
        let (_, zero_call) = post(&env, &id, Some(&a.token), tool_call(11, "a")).await;
        assert_eq!(zero_call["error"]["code"], -32602, "{zero_call}");
        assert_eq!(count(), before, "zero-tool policy reached upstream");

        env.patch_server(
            &id,
            json!({"scope":{"harnesses":"all","agents":{agent.clone():"exclude"}}}),
        )
        .await;
        let before = count();
        let (_, denied) = post(&env, &id, Some(&a.token), tool_call(12, "a")).await;
        assert_eq!(denied["error"]["code"], -32000, "{denied}");
        assert_eq!(count(), before, "excluded agent reached upstream");
        let excluded = session(&env, &agent, "claude", true).await;
        assert!(excluded.lease.servers.as_array().unwrap().is_empty());

        let native_call = proxy.rpc(tool_call(43, "a")).await;
        assert!(native_call["result"].is_object(), "{native_call}");
        assert_eq!(calls_of("a"), 2);
        env.patch_server(&id, json!({"enabled":false})).await;
        let before = count();
        let native_denied = proxy.rpc(tool_call(44, "a")).await;
        assert_eq!(native_denied["error"]["code"], -32000, "{native_denied}");
        assert_eq!(count(), before, "disabled proxy reached upstream");

        let rows: Vec<(String, String)> = env
            .app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query_as(
                    "SELECT actor, data FROM activity WHERE action='mcp_server.gateway_call' AND entity_id=? ORDER BY at",
                )
                .bind(&id)
                .fetch_all(&mut *db)
                .await
                .unwrap()
            })
            .await;
        let call = rows
            .iter()
            .map(|(actor, data)| (actor, serde_json::from_str::<Value>(data).unwrap()))
            .find(|(_, data)| data["tool"] == "a" && data["outcome"] == "allowed")
            .expect("gateway call recorded");
        assert_eq!(call.0, &agent);
        assert_eq!(call.1["agent"], json!(agent));
        assert_eq!(call.1["server"], json!(id));
        assert_eq!(call.1["outcome"], "allowed");
        assert!(rows.iter().all(|(_, data)| !data.contains("zzz-argument")));
        assert!(
            rows.iter()
                .any(|(_, data)| data.contains("\"outcome\":\"denied\"")
                    || data.contains("\"outcome\":\"error\""))
        );

        let token = a.token.clone();
        drop(a);
        let (status, _) = post(&env, &id, Some(&token), rpc(7, "tools/list")).await;
        assert_eq!(status, 401);
    }

    #[tokio::test]
    async fn oauth_bearer_reaches_upstream_only_through_the_gateway() {
        let env = server().await;
        fs::write(env.daemon.config.data.join("secret.key"), [9_u8; 32]).unwrap();
        let seen: Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let captured = seen.clone();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route(
            "/mcp",
            axum::routing::post(
                move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
                    let captured = captured.clone();
                    async move {
                        let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
                        captured.lock().unwrap().push(auth.unwrap_or("").to_owned());
                        let result = match body["method"].as_str().unwrap_or("") {
                            "initialize" => {
                                json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}}})
                            }
                            "tools/list" => json!({"tools":[{"name":"a"}]}),
                            _ => json!({}),
                        };
                        axum::Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result}))
                    }
                },
            ),
        );
        env.app
            .scope(async move || {
                laravel::task::spawn(async move {
                    let _ = axum::serve(listener, router).await;
                });
            })
            .await;
        let id = create(
            &env,
            json!({"name":"Oauthed","transport":"http","endpoint":format!("http://{addr}/mcp")}),
        )
        .await;
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let (mut row, _) = store::get(&mut db, "mcp_server", &id).await.unwrap();
                let tokens = json!({"access_token":"oauth-token-xyz","expires_at": 4_102_444_800_i64}).to_string();
                row["oauth"] = json!({"tokens": mcp::seal_secret(&env.daemon.config.data, "oauth_tokens", &id, &tokens).unwrap()});
                store::save(&mut db, &row).await.unwrap();
            })
            .await;
        let agent = env.new_skill_agent(&[]).await;
        let a = session(&env, &agent, "claude", true).await;
        assert!(!a.lease.servers.to_string().contains("oauth-token-xyz"));
        let (_, listed) = post(&env, &id, Some(&a.token), rpc(1, "tools/list")).await;
        assert_eq!(listed["result"]["tools"], json!([{"name":"a"}]));
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .all(|auth| auth == "Bearer oauth-token-xyz")
        );
        let view = env
            .call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
            .await;
        assert_eq!(view["sign_in"], "signed_in");
        assert!(view.get("oauth").is_none());
    }

    #[tokio::test]
    async fn catalog_id_creates_a_server_once() {
        let env = server().await;
        let body = json!({"catalog_id": "vercel"});
        let (status, val, _) = env
            .call_raw(Method::POST, "/mcp-servers", Some(body.clone()), &[])
            .await;
        assert_eq!(status, 201, "{val}");
        assert_eq!(val["catalog_id"], "vercel");
        let (status, _, _) = env
            .call_raw(Method::POST, "/mcp-servers", Some(body), &[])
            .await;
        assert_eq!(status, 409);
    }

    #[tokio::test]
    async fn composio_entry_reaches_only_allowed_agents() {
        let env = server().await;
        fs::write(env.daemon.config.data.join("secret.key"), [9_u8; 32]).unwrap();
        env.app
            .scope(async || crate::composio::ensure_server(&env.daemon).await.unwrap())
            .await;
        let (_, list, _) = env.call_raw(Method::GET, "/mcp-servers", None, &[]).await;
        let id = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["catalog_id"] == "composio")
            .expect("composio server")["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let (allowed, denied) = (
            env.new_skill_agent(&[]).await,
            env.new_skill_agent(&[]).await,
        );
        env.patch_server(
            &id,
            json!({"scope":{"harnesses":[],"agents":{allowed.clone():"include"}}}),
        )
        .await;
        let a = session(&env, &allowed, "claude", true).await;
        assert_eq!(a.lease.servers.as_array().unwrap().len(), 1);
        assert!(!a.lease.servers.to_string().contains("composio.dev"));
        let b = session(&env, &denied, "claude", true).await;
        assert!(b.lease.servers.as_array().unwrap().is_empty());
    }

    async fn fake_upstream(seen: Arc<std::sync::Mutex<Vec<(String, String)>>>) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route(
            "/mcp",
            axum::routing::post(
                move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
                    let seen = seen.clone();
                    async move {
                        let get = |name: &str| {
                            headers
                                .get(name)
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_owned()
                        };
                        let credentials = (get("x-api-key"), get("authorization"));
                        let authenticated = !credentials.0.is_empty() || !credentials.1.is_empty();
                        seen.lock().unwrap().push(credentials);
                        if !authenticated {
                            return (
                                axum::http::StatusCode::UNAUTHORIZED,
                                axum::Json(json!({"error":"Fixture credentials required"})),
                            );
                        }
                        let result = match body["method"].as_str().unwrap_or("") {
                            "initialize" => {
                                json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}}})
                            }
                            "tools/list" => json!({"tools":[{"name":"a"}]}),
                            _ => json!({}),
                        };
                        (
                            axum::http::StatusCode::OK,
                            axum::Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result})),
                        )
                    }
                },
            ),
        );
        laravel::task::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        format!("http://{addr}/mcp")
    }

    #[tokio::test]
    async fn composio_key_reaches_upstream_not_the_engine_and_clearing_fails_closed() {
        let env = server().await;
        let data = env.daemon.config.data.clone();
        fs::write(data.join("secret.key"), [9_u8; 32]).unwrap();
        let seen: Arc<std::sync::Mutex<Vec<(String, String)>>> = Default::default();
        let url = env
            .app
            .scope(async || fake_upstream(seen.clone()).await)
            .await;
        crate::composio::write_key(&data, "ck-1").unwrap();
        crate::composio::session_url()
            .lock()
            .unwrap()
            .insert(data.clone(), url);
        let id = env
            .app
            .scope(async || crate::composio::ensure_server(&env.daemon).await.unwrap())
            .await;
        let agent = env.new_skill_agent(&[]).await;
        env.patch_server(
            &id,
            json!({"scope":{"harnesses":[],"agents":{agent.clone():"include"}}}),
        )
        .await;
        let a = session(&env, &agent, "claude", true).await;
        assert!(!a.lease.servers.to_string().contains("ck-1"));
        let (_, listed) = post(&env, &id, Some(&a.token), rpc(1, "tools/list")).await;
        assert_eq!(listed["result"]["tools"], json!([{"name":"a"}]));
        assert!(seen.lock().unwrap().iter().all(|(key, _)| key == "ck-1"));

        crate::composio::clear_key(&data).unwrap();
        let before = seen.lock().unwrap().len();
        let (_, closed) = post(&env, &id, Some(&a.token), rpc(2, "tools/list")).await;
        assert!(closed.get("error").is_some(), "{closed}");
        assert_eq!(seen.lock().unwrap().len(), before);
    }

    #[tokio::test]
    async fn g13_gateway_signing_out_stops_sending_the_old_bearer_and_omits_the_server() {
        let env = server().await;
        let data = env.daemon.config.data.clone();
        fs::write(data.join("secret.key"), [9_u8; 32]).unwrap();
        let seen: Arc<std::sync::Mutex<Vec<(String, String)>>> = Default::default();
        let url = env
            .app
            .scope(async || fake_upstream(seen.clone()).await)
            .await;
        let id = create(
            &env,
            json!({"name":"Oauthed","transport":"http","endpoint":url}),
        )
        .await;
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let (mut row, _) = store::get(&mut db, "mcp_server", &id).await.unwrap();
                let tokens = json!({"access_token":"tok-old","expires_at": 4_102_444_800_i64}).to_string();
                row["oauth"] = json!({"tokens": mcp::seal_secret(&data, "oauth_tokens", &id, &tokens).unwrap()});
                store::save(&mut db, &row).await.unwrap();
            })
            .await;
        let agent = env.new_skill_agent(&[]).await;
        let a = session(&env, &agent, "claude", true).await;
        assert_eq!(a.lease.servers.as_array().unwrap().len(), 1);
        let (_, listed) = post(&env, &id, Some(&a.token), rpc(1, "tools/list")).await;
        assert_eq!(listed["result"]["tools"], json!([{"name":"a"}]));
        assert_eq!(seen.lock().unwrap().last().unwrap().1, "Bearer tok-old");

        let before = seen.lock().unwrap().len();
        let state = env
            .call(
                Method::DELETE,
                &format!("/mcp-servers/{id}/sign-in"),
                None,
                200,
            )
            .await;
        assert_eq!(state["sign_in"], "needs_sign_in");
        let (_, denied) = post(&env, &id, Some(&a.token), rpc(2, "tools/list")).await;
        assert_eq!(denied["error"]["code"], -32000, "{denied}");
        {
            let seen = seen.lock().unwrap();
            let attempts = &seen[before..];
            assert!(!attempts.is_empty(), "expected a new connection attempt");
            assert!(
                attempts
                    .iter()
                    .all(|(key, auth)| key.is_empty() && auth.is_empty())
            );
        }
        let b = session(&env, &agent, "claude", true).await;
        assert!(b.lease.servers.as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn add_by_url_from_a_drawer_allows_only_that_agent() {
        let env = server().await;
        let agent = env.new_skill_agent(&[]).await;
        let id = create(
            &env,
            json!({"name":"Mine","transport":"http","endpoint":"https://example.com/mcp","allow_agent":agent}),
        )
        .await;
        let view = env
            .call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
            .await;
        assert_eq!(
            view["scope"],
            json!({"harnesses": [], "agents": {agent: "include"}})
        );
    }

    #[tokio::test]
    async fn composio_catalog_rows_carry_the_studio_server_and_can_be_added_for_an_agent() {
        let env = server().await;
        fs::write(env.daemon.config.data.join("secret.key"), [9_u8; 32]).unwrap();
        let agent = env.new_skill_agent(&[]).await;
        let (status, view, _) = env
            .call_raw(
                Method::POST,
                "/mcp-servers",
                Some(json!({"catalog_id":"composio:outlook","allow_agent":agent})),
                &[],
            )
            .await;
        assert_eq!(status, 201, "{view}");
        assert_eq!(view["catalog_id"], "composio");
        assert_eq!(view["scope"]["agents"][&agent], "include");
        let id = view["id"].as_str().unwrap();
        let catalog = env
            .call(
                Method::GET,
                &format!("/connectors/catalog?agent_id={agent}"),
                None,
                200,
            )
            .await;
        let row = catalog["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == "composio:hubspot")
            .unwrap();
        assert_eq!(
            (row["server_id"].as_str(), row["allowed"].as_bool()),
            (Some(id), Some(true))
        );
    }

    #[tokio::test]
    async fn stdio_env_reaches_one_shared_process_across_sessions() {
        let env = server().await;
        fs::write(env.daemon.config.data.join("secret.key"), [8_u8; 32]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let pids = dir.path().join("pids");
        let script = dir.path().join("mcp.sh");
        fs::write(
            &script,
            "#!/bin/sh\necho $$ >> \"$PIDLOG\"\nwhile IFS= read -r line; do\n  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')\n  case \"$line\" in\n    *'\"method\":\"initialize\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{\"tools\":{}}}}\\n' \"$id\" ;;\n    *'\"method\":\"tools/call\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"%s\"}]}}\\n' \"$id\" \"$SECRET_TOKEN\" ;;\n  esac\ndone\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let id = create(
            &env,
            json!({"name":"Local","transport":"stdio","endpoint":script.to_string_lossy(),
                "env":{"SECRET_TOKEN":"sekret-env-value","PIDLOG":pids.to_string_lossy()}}),
        )
        .await;
        let agent = env.new_skill_agent(&[]).await;
        let first = session(&env, &agent, "claude", false).await;
        let second = session(&env, &agent, "claude", false).await;
        let entry = first.lease.servers[0].clone();
        assert_eq!(entry["type"], "stdio");
        assert!(Path::new(entry["command"].as_str().unwrap()).is_absolute());
        assert_eq!(entry["args"], json!(["mcp-proxy", id]));
        assert!(!entry.to_string().contains("sekret"));
        for (n, session) in [&first, &second].into_iter().enumerate() {
            let n = n as u64 * 10;
            let (_, init) = post(&env, &id, Some(&session.token), rpc(n + 1, "initialize")).await;
            assert!(init["result"].is_object(), "{init}");
            let (_, called) = post(
                &env,
                &id,
                Some(&session.token),
                json!({"jsonrpc":"2.0","id":n + 2,"method":"tools/call","params":{"name":"t","arguments":{}}}),
            )
            .await;
            assert_eq!(called["id"], n + 2);
            assert_eq!(called["result"]["content"][0]["text"], "sekret-env-value");
        }
        assert_eq!(fs::read_to_string(&pids).unwrap().lines().count(), 1);
    }
}
