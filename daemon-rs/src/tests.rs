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

use crate::{Daemon, acp, api, mcp, node, routines, store, vecmem};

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
        .join("target")
        .join("fakeengine");
    assert!(
        path.is_file(),
        "fakeengine binary missing at {}; run daemon-rs/scripts/build-fakeengine.sh first",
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
            caps["sessionCapabilities"] = {{"additionalDirectories": True}}
        elif mode == "noskills":
            caps["mcpCapabilities"] = {{"http": True, "sse": True}}
            caps["sessionCapabilities"] = {{"additionalDirectories": False}}
        elif mode == "sse_only":
            caps["mcpCapabilities"] = {{"http": False, "sse": True}}
            caps["sessionCapabilities"] = {{"additionalDirectories": True}}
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
                    key: "noskills".into(),
                    name: "NoSkills".into(),
                    command: wrap_str.clone(),
                    args: vec!["noskills".into()],
                    read_only: Some(true),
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
                    app.instance(Daemon {
                        config: app_config.clone(),
                        engines,
                        changed: watch::channel(()).0,
                        pairing_attempts: std::sync::Mutex::new((std::time::Instant::now(), 0)),
                        turns: Default::default(),
                        peers: Default::default(),
                        mcp: Default::default(),
                        drivers: Default::default(),
                        embedder: crate::embed::Embedder::new(
                            app_config.data.join("models/multilingual-e5-small"),
                        ),
                        settings: tokio::sync::Mutex::new(app_config),
                        usage: Default::default(),
                        shutting_down: AtomicBool::new(false),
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
                    });
                })
                .try_create()
                .expect("create app");
            app.boot().await.expect("boot app");
            let daemon: Arc<Daemon> = app.resolve::<Daemon>().await.into();
            let router = app.clone().into_router();
            let base = format!("http://127.0.0.1:{port}/api/v1");
            let serve_app = app.clone();
            let std_listener = listener.into_std().expect("into_std");
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("server rt");
                rt.block_on(serve_app.scope(async move || {
                    let listener =
                        tokio::net::TcpListener::from_std(std_listener).expect("from_std");
                    let _ = axum::serve(listener, router).await;
                }));
            });

            let pair_code: String = app
                .scope(async || {
                    let mut db = store::connection().await.expect("db");
                    let val = crate::http::device::new_pair_code(&mut db, port)
                        .await
                        .expect("pair code");
                    val["code"].as_str().unwrap().to_owned()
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
        self.daemon.peers.clear();
        unsafe {
            std::env::remove_var("LEGOS_FAKE_SCRIPT");
            std::env::remove_var("LEGOS_FAKE_NEW_LOG");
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
                    "../database/migrations/0002_mcp_skills_routines.sql"
                ))
                .execute(&mut *db)
                .await;
                for stmt in [
                    "DELETE FROM attachments",
                    "DELETE FROM messages",
                    "DELETE FROM engine_sessions",
                    "DELETE FROM engine_probes",
                    "DELETE FROM idempotency",
                    "DELETE FROM events",
                    "DELETE FROM skill_confirmations",
                    "DELETE FROM skill_inputs",
                    "DELETE FROM skill_settings",
                    "DELETE FROM skill_versions",
                    "DELETE FROM activity",
                    "DELETE FROM entities",
                ] {
                    sqlx::query(stmt)
                        .execute(&mut *db)
                        .await
                        .expect("clean table");
                }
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
    assert!(data.contains(&format!("skills/notes/{}", text["hash"].as_str().unwrap())));
    assert!(!data.contains("skills/deploy"));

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
    assert!(data.contains(&format!("skills/deploy/{}", exec["hash"].as_str().unwrap())));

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
    for (key, v) in [("a", &v1), ("b", &v2)] {
        let side = &got[key];
        assert_eq!(side["hash"], v["hash"]);
        assert!(
            side["text"]
                .as_str()
                .unwrap()
                .contains(&format!("skills/notes/{}", v["hash"].as_str().unwrap()))
        );
        assert_eq!(side["stop_reason"], "end_turn");
        assert_eq!(side["usage"], json!({"totalTokens": 7}));
    }
    let runs = env.runs_of(&agent_id, 2).await;
    let hashes = json!(runs).to_string();
    assert!(hashes.contains(v1["hash"].as_str().unwrap()));
    assert!(hashes.contains(v2["hash"].as_str().unwrap()));
    assert!(hashes.contains("skill_test"));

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
    assert!(!before["text"].as_str().unwrap().contains("skills/deploy"));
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
    assert!(
        after["text"]
            .as_str()
            .unwrap()
            .contains(&format!("skills/deploy/{}", dep["hash"].as_str().unwrap()))
    );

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

#[test]
fn test_cron_matching() {
    let cases = [
        (
            "*/15 9-17 * * 1-5",
            Utc.with_ymd_and_hms(2026, 12, 7, 9, 30, 0).unwrap(),
            true,
        ),
        (
            "*/15 9-17 * * 1-5",
            Utc.with_ymd_and_hms(2026, 12, 6, 9, 30, 0).unwrap(),
            false,
        ),
        (
            "0 0 1,15 * 0",
            Utc.with_ymd_and_hms(2026, 12, 6, 0, 0, 0).unwrap(),
            true,
        ),
        (
            "0 0 1,15 * 7",
            Utc.with_ymd_and_hms(2026, 12, 6, 0, 0, 0).unwrap(),
            true,
        ),
    ];
    for (spec_str, at, want) in cases {
        let spec = routines::parse_cron(spec_str).expect("parse cron");
        assert_eq!(spec.matches(&at), want, "{spec_str} at {at}");
    }
    assert!(routines::parse_cron("*/9223372036854775807 * * * *").is_ok());
}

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
    assert_eq!(ws["default_policy"], "ask");
    env.call(
        Method::PATCH,
        "/workspace/settings",
        Some(json!({"default_policy": "allow-tests"})),
        412,
    )
    .await;
    let (st, updated, _) = env
        .call_raw(
            Method::PATCH,
            "/workspace/settings",
            Some(json!({"default_policy": "allow-tests", "monthly_spend_limit_usd": 750})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(updated["default_policy"], "allow-tests");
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
            Some(json!({"default_policy": "read-only"})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(updated["default_policy"], "read-only");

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
                                .write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n")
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
    assert!(
        servers1
            .iter()
            .any(|s| s["name"] == "Streamable Server" && s["type"] == "http")
    );
    assert!(
        servers1
            .iter()
            .any(|s| s["name"] == "Legacy SSE Server" && s["type"] == "sse")
    );

    env.skill_turn(&sse_agent, space_id).await;
    let log2 = fs::read_to_string(&log_path).unwrap();
    let frame2: Value = serde_json::from_str(log2.lines().last().unwrap()).unwrap();
    let servers2 = frame2["mcpServers"].as_array().unwrap();
    assert!(!servers2.iter().any(|s| s["name"] == "Streamable Server"));
    assert!(!servers2.iter().any(|s| s["name"] == "legos"));
    assert!(
        servers2
            .iter()
            .any(|s| s["name"] == "Legacy SSE Server" && s["type"] == "sse")
    );
}

#[tokio::test]
async fn test_acp_skill_directories_negotiated_before_send_or_record() {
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
        frame1["additionalDirectories"]
            .to_string()
            .contains(&format!("skills/guide/{hash}"))
    );
    let runs1 = env.runs_of(&supported_agent, 1).await;
    assert!(runs1[0]["skills"].to_string().contains(hash));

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
    assert!(f1["mcpServers"].to_string().contains("19991"));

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
    assert!(f3["mcpServers"].to_string().contains("19992"));
    assert!(!f3["mcpServers"].to_string().contains("19991"));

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
    let _script = set_fake_script(json!({
        "Kai": [
            [{"text": "ok"}],
            [
                {"mcp": "issue_report", "args": {"status": "done", "summary": "done"}},
                {"text": "goal reply"}
            ],
            [{"text": "studio reply"}]
        ]
    }));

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
        f1["additionalDirectories"]
            .to_string()
            .contains(&format!("skills/guide/{hash}")),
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
        !f2["additionalDirectories"]
            .to_string()
            .contains("skills/guide"),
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
        f3["additionalDirectories"]
            .to_string()
            .contains(&format!("skills/guide/{hash}")),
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
        !f4["additionalDirectories"]
            .to_string()
            .contains("skills/guide"),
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
                                "HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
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
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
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
