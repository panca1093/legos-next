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
            Some(json!({"force":true})),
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
        Some(json!({})),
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
        Some(json!({})),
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
            Some(json!({})),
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
