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
    echo "Open https://accounts.google.com/o/oauth2/auth?x=1"; sleep 30;;
esac
"#;

pub(super) fn install_fakes(dir: &Path) -> PathBuf {
    let bin = dir.join("loginbin");
    fs::create_dir_all(&bin).unwrap();
    for name in ["claude", "codex", "agy"] {
        let path = bin.join(name);
        fs::write(&path, FAKE.replace("NAME", name)).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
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
        crate::usage::resolve_binary(&engine, "codex"),
        bin.join("codex").into_os_string()
    );
    let recipe = crate::login::recipe("codex").unwrap();
    assert_eq!(
        crate::login::status(&engine, &recipe).await,
        crate::login::Status::In(None)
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
