use super::*;

const FAKE: &str = r#"#!/bin/sh
d=$(dirname "$0"); n=NAME
st=$(cat "$d/$n.state" 2>/dev/null || echo out)
case "$*" in
  "auth status"|"login status"|"login --status")
    case $st in
      in) echo '{"loggedIn":true,"email":"t@x.dev"}'; exit 0;;
      net) echo "dial tcp: lookup oauth2.googleapis.com: no such host" >&2; exit 1;;
    esac
    echo '{"loggedIn":false}'; exit 1;;
esac
echo "$*" > "$d/$n.argv"
env > "$d/$n.env"
case $n in
  claude)
    printf '\033[1mOpen\033[0m https://claude.ai/oauth/authorize?code=true&x=1\n'
    printf 'Paste code> '; read c
    [ "$c" = good ] && { echo in > "$d/$n.state"; exit 0; }
    exit 1;;
  codex)
    echo "Visit https://auth.openai.com/codex/device"; echo "Code: ABCD-12345"
    i=0; while [ ! -f "$d/codex.approve" ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done
    [ -f "$d/codex.approve" ] && { rm "$d/codex.approve"; echo in > "$d/$n.state"; exit 0; }
    exit 1;;
  agy)
    if [ "$1" = "acp" ]; then
      exec env LEGOS_FAKE_SCRIPT="$d/script.json" LEGOS_FAKE_AUTH_LOG="$d/agy.auth" "FAKEENGINE"
    fi
    echo "Open https://accounts.google.com/o/oauth2/auth?x=1"; sleep 30;;
esac
"#;

pub(super) fn install_fakes(dir: &Path, fakeengine: &Path) -> PathBuf {
    let bin = dir.join("loginbin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("script.json"), "{}").unwrap();
    let fake_str = fakeengine.to_string_lossy();
    for name in ["claude", "codex", "agy"] {
        let path = bin.join(name);
        fs::write(
            &path,
            FAKE.replace("NAME", name).replace("FAKEENGINE", &fake_str),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let claude_acp = bin.join("claude-agent-acp");
    fs::write(
        &claude_acp,
        format!(
            "#!/bin/sh\nd=$(dirname \"$0\")\nexec env LEGOS_FAKE_SCRIPT=\"$d/script.json\" LEGOS_FAKE_AUTH_LOG=\"$d/claude.auth\" LEGOS_FAKE_AUTH_ENV=ANTHROPIC_API_KEY \"{fake_str}\"\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&claude_acp, fs::Permissions::from_mode(0o755)).unwrap();
    let gemini = bin.join("gemini");
    fs::write(
        &gemini,
        format!(
            "#!/bin/sh\nd=$(dirname \"$0\")\nif [ -n \"$GEMINI_API_KEY\" ]; then exec env LEGOS_FAKE_SCRIPT=\"$d/script.json\" LEGOS_FAKE_AUTH_LOG=\"$d/gemini.auth\" LEGOS_FAKE_AUTH_ENV=GEMINI_API_KEY \"{fake_str}\"; fi\nread -r init\necho '{{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"result\":{{\"protocolVersion\":1}}}}'\nread -r session || exit 0\necho '{{\"jsonrpc\":\"2.0\",\"id\":\"2\",\"error\":{{\"code\":-32000,\"message\":\"Authentication required\"}}}}'\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&gemini, fs::Permissions::from_mode(0o755)).unwrap();
    let opencode = bin.join("opencode");
    fs::write(
        &opencode,
        format!(
            "#!/bin/sh\nd=$(dirname \"$0\")\ncase \"$*\" in\n  \"auth list --format json --standalone\") echo '[]'; exit 0;;\nesac\ne=OPENAI_API_KEY; [ -n \"$OPENROUTER_API_KEY\" ] && e=OPENROUTER_API_KEY\nexec env LEGOS_FAKE_SCRIPT=\"$d/script.json\" LEGOS_FAKE_AUTH_LOG=\"$d/opencode.auth\" LEGOS_FAKE_AUTH_ENV=$e \"{fake_str}\"\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&opencode, fs::Permissions::from_mode(0o755)).unwrap();
    for name in ["kimi", "copilot", "pi-acp"] {
        let p = bin.join(name);
        fs::write(&p, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

fn set_state(env: &Env, name: &str, state: &str) {
    fs::write(
        env.data.join("loginbin").join(format!("{name}.state")),
        state,
    )
    .unwrap();
}

#[cfg(target_os = "macos")]
fn auth_log(env: &Env, name: &str) -> Vec<String> {
    let path = env.data.join("loginbin").join(format!("{name}.auth"));
    let lines = fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let _ = fs::remove_file(path);
    lines
}

async fn get(env: &Env, engine: &str) -> Value {
    env.call(
        Method::GET,
        &format!("/engines/eng_{engine}/login"),
        None,
        200,
    )
    .await
}

async fn until(env: &Env, engine: &str, ready: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let data = get(env, engine).await;
        if ready(&data) {
            return data;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("login state never reached for {engine}");
}

async fn events(env: &Env, engine: &str, after: i64) -> Vec<Value> {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let rows: Vec<(String,)> = sqlx::query_as(
                "SELECT data FROM events WHERE type = 'engine.login' AND seq > ? ORDER BY seq",
            )
            .bind(after)
            .fetch_all(&mut *db)
            .await
            .unwrap();
            rows.into_iter()
                .map(|(data,)| serde_json::from_str::<Value>(&data).unwrap())
                .filter(|data| data["engine_id"] == format!("eng_{engine}"))
                .collect()
        })
        .await
}

async fn head(env: &Env) -> i64 {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar("SELECT coalesce(max(seq),0) FROM events")
                .fetch_one(&mut *db)
                .await
                .unwrap()
        })
        .await
}

fn last_state(events: &[Value]) -> Option<&str> {
    events.last().and_then(|e| e["state"].as_str())
}

#[tokio::test]
async fn login_status_maps_every_outcome() {
    let env = server().await;
    set_state(&env, "claude", "in");
    let data = get(&env, "claude").await;
    assert_eq!(data["state"], "signed_in");
    assert_eq!(data["signed_in"], true);
    assert_eq!(data["account"], "t@x.dev");
    set_state(&env, "claude", "out");
    assert_eq!(get(&env, "claude").await["state"], "signed_out");
    set_state(&env, "agy", "net");
    let data = get(&env, "antigravity").await;
    assert_eq!(data["state"], "unknown");
    assert_eq!(data["signed_in"], false);
    set_state(&env, "agy", "out");
    assert_eq!(get(&env, "antigravity").await["state"], "signed_out");
    assert_eq!(get(&env, "fake").await["state"], "unknown");
    env.call(Method::GET, "/engines/eng_missing/login", None, 404)
        .await;
    env.call(
        Method::POST,
        "/engines/eng_fake/login",
        Some(json!({})),
        422,
    )
    .await;
}

#[tokio::test]
async fn locked_keychain_without_a_stored_key_leaves_account_sign_in_working() {
    let env = server().await;
    env.daemon.apikeys.set_locked(true);
    set_state(&env, "claude", "in");
    let data = get(&env, "claude").await;
    assert_eq!(data["state"], "signed_in");
    assert_eq!(data["auth_method"], "account");
    assert_eq!(data["api_key_configured"], false);
    set_state(&env, "claude", "out");
    assert_eq!(get(&env, "claude").await["state"], "signed_out");
    env.daemon.apikeys.set_locked(false);
}

#[tokio::test]
async fn login_claude_code_paste_flow_force_and_cancel() {
    let env = server().await;
    let start = head(&env).await;
    set_state(&env, "claude", "in");
    let done = env
        .call(
            Method::POST,
            "/engines/eng_claude/login",
            Some(json!({})),
            200,
        )
        .await;
    assert_eq!(done["state"], "signed_in");
    assert!(events(&env, "claude", start).await.is_empty());

    let forced = env
        .call(
            Method::POST,
            "/engines/eng_claude/login",
            Some(json!({"manual":true,"force":true})),
            202,
        )
        .await;
    assert_eq!(forced["kind"], "browser_code");
    let data = until(&env, "claude", |d| d["active"]["url"].is_string()).await;
    assert_eq!(data["state"], "in_progress");
    assert_eq!(
        data["active"]["url"],
        "https://claude.ai/oauth/authorize?code=true&x=1"
    );
    let argv = fs::read_to_string(env.data.join("loginbin/claude.argv")).unwrap();
    assert_eq!(argv.trim(), "auth login --claudeai");
    let terminals = env.call(Method::GET, "/terminals", None, 200).await;
    assert!(terminals["items"].as_array().unwrap().is_empty());
    env.call(Method::DELETE, "/engines/eng_claude/login", None, 204)
        .await;
    assert_eq!(get(&env, "claude").await["state"], "signed_in");
    assert_eq!(
        last_state(&events(&env, "claude", start).await),
        Some("cancelled")
    );

    set_state(&env, "claude", "out");
    env.call(
        Method::POST,
        "/engines/eng_claude/login",
        Some(json!({"manual":true})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["active"]["url"].is_string()).await;
    env.call(
        Method::POST,
        "/engines/eng_claude/login/code",
        Some(json!({"code":"wrong"})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["state"] == "signed_out").await;
    let seen = events(&env, "claude", start).await;
    let last = seen.last().unwrap();
    assert_eq!(
        (last["state"].as_str(), last["cause"].as_str()),
        (Some("failed"), Some("code_rejected"))
    );

    env.call(
        Method::POST,
        "/engines/eng_claude/login",
        Some(json!({"manual":true})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["active"]["url"].is_string()).await;
    env.call(
        Method::POST,
        "/engines/eng_claude/login/code",
        Some(json!({"code":"good"})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["state"] == "signed_in").await;
    let seen = events(&env, "claude", start).await;
    let last = seen.last().unwrap();
    assert_eq!(
        (last["state"].as_str(), last["account"].as_str()),
        (Some("signed_in"), Some("t@x.dev"))
    );
    let blob = serde_json::to_string(&seen).unwrap();
    assert!(!blob.contains("Paste code") && !blob.contains("good") && !blob.contains("wrong"));
    env.call(
        Method::POST,
        "/engines/eng_claude/login/code",
        Some(json!({"code":"x"})),
        409,
    )
    .await;
}

#[tokio::test]
async fn login_codex_device_code_finishes_on_its_own() {
    let env = server().await;
    let start = head(&env).await;
    set_state(&env, "codex", "out");
    let started = env
        .call(
            Method::POST,
            "/engines/eng_codex/login",
            Some(json!({"manual":true})),
            202,
        )
        .await;
    assert_eq!(started["kind"], "device_code");
    let data = until(&env, "codex", |d| d["active"]["code"].is_string()).await;
    assert_eq!(data["active"]["code"], "ABCD-12345");
    assert_eq!(
        data["active"]["url"],
        "https://auth.openai.com/codex/device"
    );
    env.call(
        Method::POST,
        "/engines/eng_codex/login/code",
        Some(json!({"code":"x"})),
        409,
    )
    .await;
    fs::write(env.data.join("loginbin/codex.approve"), "").unwrap();
    until(&env, "codex", |d| d["state"] == "signed_in").await;
    assert_eq!(
        last_state(&events(&env, "codex", start).await),
        Some("signed_in")
    );
}

#[tokio::test]
async fn login_times_out_and_new_start_replaces_old() {
    let env = server().await;
    let start = head(&env).await;
    set_state(&env, "agy", "out");
    env.daemon.logins.timeout_ms.store(1500, Ordering::Relaxed);
    let started = env
        .call(
            Method::POST,
            "/engines/eng_antigravity/login",
            Some(json!({})),
            202,
        )
        .await;
    assert!(matches!(
        started["kind"].as_str(),
        Some("browser_only" | "browser_code")
    ));
    let data = until(&env, "antigravity", |d| d["active"]["url"].is_string()).await;
    assert_eq!(
        data["active"]["url"],
        "https://accounts.google.com/o/oauth2/auth?x=1"
    );
    env.call(
        Method::POST,
        "/engines/eng_antigravity/login",
        Some(json!({})),
        202,
    )
    .await;
    until(&env, "antigravity", |d| d["state"] == "signed_out").await;
    let seen = events(&env, "antigravity", start).await;
    assert!(seen.iter().any(|e| e["state"] == "cancelled"));
    let last = seen.last().unwrap();
    assert_eq!(
        (last["state"].as_str(), last["cause"].as_str()),
        (Some("failed"), Some("timeout"))
    );
    env.daemon.logins.timeout_ms.store(0, Ordering::Relaxed);
}

#[tokio::test]
async fn login_child_env_drops_gh_credentials() {
    let env = server().await;
    unsafe { std::env::set_var("GH_TOKEN", "secret-gh") };
    set_state(&env, "claude", "out");
    env.call(
        Method::POST,
        "/engines/eng_claude/login",
        Some(json!({"manual":true})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["active"]["url"].is_string()).await;
    env.call(Method::DELETE, "/engines/eng_claude/login", None, 204)
        .await;
    unsafe { std::env::remove_var("GH_TOKEN") };
    let seen = fs::read_to_string(env.data.join("loginbin/claude.env")).unwrap();
    assert!(!seen.contains("secret-gh") && !seen.contains("GH_TOKEN="));
    assert!(seen.contains("GH_CONFIG_DIR="));
}

#[tokio::test]
async fn concurrent_login_starts_leave_one_live_pty() {
    let env = server().await;
    set_state(&env, "agy", "out");
    let call = || {
        env.call(
            Method::POST,
            "/engines/eng_antigravity/login",
            Some(json!({})),
            202,
        )
    };
    let start = head(&env).await;
    tokio::join!(call(), call());
    until(&env, "antigravity", |d| d["active"]["url"].is_string()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let seen = events(&env, "antigravity", start).await;
    let count = |state: &str| seen.iter().filter(|e| e["state"] == state).count();
    assert_eq!(count("cancelled"), 1);
    env.call(Method::DELETE, "/engines/eng_antigravity/login", None, 204)
        .await;
}

#[tokio::test]
async fn managed_install_dir_is_found_for_status() {
    let dir = std::env::temp_dir().join(format!("legos-managed-{}", std::process::id()));
    crate::install::init(&dir, false).await;
    let engines = crate::install::engines_dir().unwrap().to_path_buf();
    let bin = engines.join("codex-key/node_modules/.bin");
    fs::create_dir_all(&bin).unwrap();
    let script = "#!/bin/sh\ncase \"$*\" in \"login status\") echo ok; exit 0;; esac\nexit 2\n";
    for name in ["codex-managed-acp", "codex"] {
        fs::write(bin.join(name), script).unwrap();
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let engine = acp::Engine {
        key: "codex".into(),
        name: "Codex".into(),
        command: "codex-managed-acp".into(),
        args: vec![],
        read_only: None,
        custom: false,
    };
    assert_eq!(
        crate::install::resolve_binary(&engine, "codex"),
        bin.join("codex").into_os_string()
    );
    let recipe = domain::engines::recipe("codex").unwrap();
    assert_eq!(
        infrastructure::engines::sign_in::status(&engine, &recipe).await,
        domain::engines::Status::In(None)
    );
    fs::remove_dir_all(engines.join("codex-key")).ok();
}

#[tokio::test]
async fn login_url_and_code_reach_live_subscribers_but_never_the_events_table() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{connect_async, tungstenite::Message};
    let env = server().await;
    let start = head(&env).await;
    set_state(&env, "codex", "out");
    let ticket = env
        .call(
            Method::POST,
            "/stream-tickets",
            Some(json!({"target":"stream"})),
            201,
        )
        .await;
    let url = format!(
        "{}/stream?ticket={}",
        env.base.replacen("http:", "ws:", 1),
        store::field(&ticket, "ticket")
    );
    let (mut socket, _) = connect_async(url).await.unwrap();
    socket
        .send(Message::text(
            json!({"op":"subscribe","topics":["node"]}).to_string(),
        ))
        .await
        .unwrap();
    env.call(
        Method::POST,
        "/engines/eng_codex/login",
        Some(json!({"manual":true})),
        202,
    )
    .await;
    let live = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
                continue;
            };
            let frame: Value = serde_json::from_str(&text).unwrap();
            if frame["type"] == "engine.login" && frame["data"]["state"] == "waiting" {
                return frame["data"].clone();
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(live["code"], "ABCD-12345");
    assert_eq!(live["url"], "https://auth.openai.com/codex/device");
    let active = get(&env, "codex").await;
    assert_eq!(active["active"]["code"], "ABCD-12345");
    let stored = events(&env, "codex", start).await;
    assert_eq!(last_state(&stored), Some("waiting"));
    let blob = serde_json::to_string(&stored).unwrap();
    assert!(!blob.contains("ABCD-12345") && !blob.contains("auth.openai.com"));
    env.call(Method::DELETE, "/engines/eng_codex/login", None, 204)
        .await;
}

#[tokio::test]
async fn forwarded_login_uses_codes_even_on_a_desktop() {
    let env = server().await;
    for (key, bin, kind, args) in [
        ("claude", "claude", "browser_code", "auth login --claudeai"),
        ("codex", "codex", "device_code", "login --device-auth"),
        ("antigravity", "agy", "browser_code", "login --no-browser"),
    ] {
        set_state(&env, bin, "out");
        let path = format!("/engines/eng_{key}/login");
        let (code, data, _) = env
            .call_raw(
                Method::POST,
                &path,
                Some(json!({})),
                &[("x-real-ip", "192.0.2.1")],
            )
            .await;
        assert_eq!(code, 202);
        assert_eq!(data["kind"], kind);
        until(&env, key, |d| d["active"]["url"].is_string()).await;
        let dir = env.data.join("loginbin");
        assert_eq!(
            fs::read_to_string(dir.join(format!("{bin}.argv")))
                .unwrap()
                .trim(),
            args
        );
        assert!(
            fs::read_to_string(dir.join(format!("{bin}.env")))
                .unwrap()
                .lines()
                .any(|line| line == "BROWSER=true")
        );
        env.call(Method::DELETE, &path, None, 204).await;
    }
}

#[tokio::test]
async fn failed_account_switch_does_not_report_the_old_account_as_success() {
    let env = server().await;
    set_state(&env, "claude", "in");
    let start = head(&env).await;
    env.call(
        Method::POST,
        "/engines/eng_claude/login",
        Some(json!({"force":true,"manual":true})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["active"]["url"].is_string()).await;
    env.call(
        Method::POST,
        "/engines/eng_claude/login/code",
        Some(json!({"code":"wrong"})),
        202,
    )
    .await;
    until(&env, "claude", |d| d["state"] == "signed_in").await;
    assert_eq!(
        last_state(&events(&env, "claude", start).await),
        Some("failed")
    );
    set_state(&env, "claude", "out");
}

#[tokio::test]
async fn api_key_capability_boundary_and_remote_rejection() {
    let env = server().await;
    set_state(&env, "claude", "out");
    set_state(&env, "codex", "out");
    set_state(&env, "agy", "out");

    // Local macOS reports api_key_supported for claude & antigravity, never codex.
    let claude = get(&env, "claude").await;
    assert_eq!(claude["api_key_supported"], cfg!(target_os = "macos"));
    assert_eq!(claude["api_key_configured"], false);
    let agy = get(&env, "antigravity").await;
    assert_eq!(agy["api_key_supported"], cfg!(target_os = "macos"));
    let codex = get(&env, "codex").await;
    assert_eq!(codex["api_key_supported"], false);

    // Forwarded/proxied request reports api_key_supported=false and rejects POST/DELETE with 403.
    let (code, forwarded, _) = env
        .call_raw(
            Method::GET,
            "/engines/eng_claude/login",
            None,
            &[("x-real-ip", "192.0.2.1")],
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(forwarded["api_key_supported"], false);

    let (code, _, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_claude/login/api-key",
            Some(json!({"api_key": "sk-ant-dummy-remote-reject"})),
            &[("origin", "tauri://localhost"), ("x-real-ip", "192.0.2.1")],
        )
        .await;
    assert_eq!(code, 403);

    // Plain browser origin is rejected with 403.
    let (code, _, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_claude/login/api-key",
            Some(json!({"api_key": "sk-ant-dummy-browser-reject"})),
            &[("origin", "http://127.0.0.1:7420")],
        )
        .await;
    assert_eq!(code, 403);

    // Codex API key is rejected with 422 (unsupported per D33).
    let (code, _, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_codex/login/api-key",
            Some(json!({"api_key": "sk-dummy-codex-unsupported"})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 422);
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn api_key_claude_and_antigravity_verify_store_delete_and_never_leak() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let env = server().await;
    let start = head(&env).await;
    set_state(&env, "claude", "in");
    set_state(&env, "agy", "out");

    // Local stub HTTP server validating Anthropic x-api-key and Gemini x-goog-api-key.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let probe_server = env
        .app
        .scope(async move || {
            laravel::task::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0_u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                    let status = if req.contains("x-api-key: sk-ant-good-dummy-001")
                        || req.contains("x-goog-api-key: aizagooddummy002")
                    {
                        "200 OK"
                    } else {
                        "401 Unauthorized"
                    };
                    let body = if status.starts_with("200") {
                        r#"{"data":[]}"#
                    } else {
                        r#"{"error":{"message":"invalid key"}}"#
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            })
            .abort_handle()
        })
        .await;

    env.daemon.apikeys.set_test_endpoints(
        Some(format!("http://{addr}/v1/models")),
        Some(format!("http://{addr}/v1beta/models")),
    );

    let bad_claude = "sk-ant-bad-dummy-999";
    let good_claude = "sk-ant-good-dummy-001";
    let good_gemini = "AIzaGoodDummy002";

    // Stale OAuth session must NOT mask a rejected API key; prior account is preserved.
    let (code, err, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_claude/login/api-key",
            Some(json!({"api_key": bad_claude})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 422);
    assert_eq!(err["code"], "api_key_rejected");
    assert!(!err.to_string().contains(bad_claude));
    let after_reject = get(&env, "claude").await;
    assert_eq!(after_reject["state"], "signed_in");
    assert_eq!(after_reject["auth_method"], "account");
    assert_eq!(after_reject["api_key_configured"], false);

    // Valid Claude API key succeeds, stores in fake Keychain, and switches auth_method to api_key.
    set_state(&env, "claude", "out");
    let (code, saved, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_claude/login/api-key",
            Some(json!({"api_key": good_claude})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(saved["state"], "signed_in");
    assert_eq!(saved["auth_method"], "api_key");
    assert_eq!(saved["api_key_configured"], true);
    assert!(!saved.to_string().contains(good_claude));
    // The probe that accepted the key must have seen it in the environment.
    assert!(auth_log(&env, "claude").contains(&format!("env ANTHROPIC_API_KEY={good_claude}")));

    // Removing the Studio key restores prior CLI state without touching CLI credentials.
    set_state(&env, "claude", "in");
    let (code, removed, _) = env
        .call_raw(
            Method::DELETE,
            "/engines/eng_claude/login/api-key",
            None,
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(removed["state"], "signed_in");
    assert_eq!(removed["auth_method"], "account");
    assert_eq!(removed["api_key_configured"], false);

    // Valid Antigravity API key succeeds with no OAuth session.
    let (code, saved_agy, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_antigravity/login/api-key",
            Some(json!({"api_key": good_gemini})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(saved_agy["state"], "signed_in");
    assert_eq!(saved_agy["auth_method"], "api_key");
    assert_eq!(saved_agy["api_key_configured"], true);
    // Antigravity gets the key over ACP authenticate, not the environment.
    assert!(auth_log(&env, "agy").contains(&format!("authenticate gemini-api-key {good_gemini}")));

    // Scan events and database bytes for any dummy secret.
    let stored_events = serde_json::to_string(&events(&env, "claude", start).await).unwrap()
        + &serde_json::to_string(&events(&env, "antigravity", start).await).unwrap();
    let db_bytes = fs::read(env.data.join("legos-rs.db")).unwrap();
    let wal_bytes = fs::read(env.data.join("legos-rs.db-wal")).unwrap_or_default();
    let db_text = format!(
        "{}{}",
        String::from_utf8_lossy(&db_bytes),
        String::from_utf8_lossy(&wal_bytes)
    );
    for secret in [bad_claude, good_claude, good_gemini] {
        assert!(!stored_events.contains(secret), "secret leaked in events");
        assert!(!db_text.contains(secret), "secret leaked in studio.db");
    }

    // Locked Keychain fails closed (503 keychain_unavailable) and never falls back to OAuth.
    env.daemon.apikeys.set_locked(true);
    let (code, locked_err, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_claude/login/api-key",
            Some(json!({"api_key": good_claude})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 503);
    assert_eq!(locked_err["code"], "keychain_unavailable");
    assert_eq!(get(&env, "antigravity").await["state"], "unknown");
    assert_eq!(get(&env, "claude").await["state"], "signed_in");
    env.daemon.apikeys.set_locked(false);

    // Clean up stored Antigravity key so sibling tests see a clean store.
    let (code, _, _) = env
        .call_raw(
            Method::DELETE,
            "/engines/eng_antigravity/login/api-key",
            None,
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 200);
    env.daemon.apikeys.set_test_endpoints(None, None);

    probe_server.abort();
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn api_key_wave1_gemini_and_opencode_enabled_others_unsupported() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let env = server().await;

    // Gemini CLI & OpenCode report api_key_supported on local macOS; Kimi, Copilot & Pi do not.
    assert_eq!(
        get(&env, "gemini").await["api_key_supported"],
        cfg!(target_os = "macos")
    );
    assert_eq!(
        get(&env, "opencode").await["api_key_supported"],
        cfg!(target_os = "macos")
    );
    for unsupported in ["kimi", "copilot", "pi"] {
        let info = get(&env, unsupported).await;
        assert_eq!(info["api_key_supported"], false, "{unsupported}");
        let (code, _, _) = env
            .call_raw(
                Method::POST,
                &format!("/engines/eng_{unsupported}/login/api-key"),
                Some(json!({"api_key": "sk-dummy-unsupported-99"})),
                &[("origin", "tauri://localhost")],
            )
            .await;
        assert_eq!(code, 422, "{unsupported}");
    }

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let probe_server = env
        .app
        .scope(async move || {
            laravel::task::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0_u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                    let ok = req.contains("x-goog-api-key: aizageminidummy003")
                        || req.contains("authorization: bearer sk-openai-dummy-004")
                        || (req.starts_with("get /api/v1/key ")
                            && req.contains("authorization: bearer sk-or-dummy-005"));
                    let management = req.contains("authorization: bearer sk-or-management");
                    let ok = ok || management;
                    let status = if ok { "200 OK" } else { "401 Unauthorized" };
                    let body = if management {
                        r#"{"data":{"is_management_key":true}}"#
                    } else if ok {
                        r#"{"data":[]}"#
                    } else {
                        r#"{"error":{"message":"invalid"}}"#
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            })
            .abort_handle()
        })
        .await;

    env.daemon
        .apikeys
        .set_test_endpoints(None, Some(format!("http://{addr}/v1beta/models")));
    env.daemon
        .apikeys
        .set_test_openai_endpoint(Some(format!("http://{addr}/v1/models")));
    env.daemon
        .apikeys
        .set_test_openrouter_endpoint(Some(format!("http://{addr}/api/v1/key")));

    // Gemini CLI API key flow
    let (code, saved_gem, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_gemini/login/api-key",
            Some(json!({"api_key": "AIzaGeminiDummy003"})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(saved_gem["auth_method"], "api_key");
    assert_eq!(saved_gem["api_key_configured"], true);
    assert!(auth_log(&env, "gemini").contains(&"env GEMINI_API_KEY=AIzaGeminiDummy003".to_owned()));
    assert_eq!(get(&env, "gemini").await["state"], "signed_in");

    // OpenCode OpenAI API key flow
    let (code, saved_oc, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_opencode/login/api-key",
            Some(json!({"api_key": "sk-openai-dummy-004"})),
            &[("origin", "tauri://localhost")],
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(saved_oc["auth_method"], "api_key");
    assert_eq!(saved_oc["api_key_configured"], true);
    assert!(
        auth_log(&env, "opencode").contains(&"env OPENAI_API_KEY=sk-openai-dummy-004".to_owned())
    );
    assert_eq!(get(&env, "opencode").await["state"], "signed_in");

    // An `sk-or-` key belongs to OpenRouter: its own check and its own variable.
    let path = "/engines/eng_opencode/login/api-key";
    let origin = [("origin", "tauri://localhost")];
    let (code, err, _) = env
        .call_raw(
            Method::POST,
            path,
            Some(json!({"api_key": "sk-or-wrong"})),
            &origin,
        )
        .await;
    assert_eq!(
        (code, err["code"].as_str()),
        (422, Some("api_key_rejected"))
    );
    let stored = || env.daemon.apikeys.get("opencode").unwrap();
    assert_eq!(stored().as_deref(), Some("sk-openai-dummy-004"));
    let (code, err, _) = env
        .call_raw(
            Method::POST,
            path,
            Some(json!({"api_key": "sk-or-management"})),
            &origin,
        )
        .await;
    assert_eq!(
        (code, err["code"].as_str()),
        (422, Some("api_key_rejected"))
    );
    assert!(err.to_string().contains("management key"), "{err}");
    assert_eq!(stored().as_deref(), Some("sk-openai-dummy-004"));
    let (code, saved_or, _) = env
        .call_raw(
            Method::POST,
            path,
            Some(json!({"api_key": "sk-or-dummy-005"})),
            &origin,
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(saved_or["api_key_configured"], true);
    assert_eq!(stored().as_deref(), Some("sk-or-dummy-005"));
    assert!(
        auth_log(&env, "opencode").contains(&"env OPENROUTER_API_KEY=sk-or-dummy-005".to_owned())
    );

    // Remove both keys cleanly
    for key in ["gemini", "opencode"] {
        let (code, removed, _) = env
            .call_raw(
                Method::DELETE,
                &format!("/engines/eng_{key}/login/api-key"),
                None,
                &[("origin", "tauri://localhost")],
            )
            .await;
        assert_eq!(code, 200);
        assert_eq!(removed["api_key_configured"], false);
    }

    env.daemon.apikeys.set_test_endpoints(None, None);
    env.daemon.apikeys.set_test_openai_endpoint(None);
    env.daemon.apikeys.set_test_openrouter_endpoint(None);
    probe_server.abort();
}

#[tokio::test]
async fn a_sign_in_whose_request_was_cut_off_is_not_shown_as_running() {
    let env = server().await;
    set_state(&env, "claude", "out");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let held = laravel::db::sqlx::Connection::begin_with(&mut *db, "BEGIN IMMEDIATE")
                .await
                .unwrap();
            let cut_off = env
                .client
                .post(format!("{}/engines/eng_claude/login", env.base))
                .bearer_auth(&env.token)
                .json(&json!({"manual":true}))
                .timeout(Duration::from_millis(2500))
                .send()
                .await;
            assert!(cut_off.is_err(), "the answer waits for the database");
            drop(held);
        })
        .await;
    until(&env, "claude", |data| data["state"] != "in_progress").await;
}
