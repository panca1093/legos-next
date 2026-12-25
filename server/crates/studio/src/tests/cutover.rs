use std::fs;

use super::*;
use crate::security::{hash, use_ticket as consume_ticket};

async fn clear_pair_limit(env: &Env) {
    security_cases(env).await.limits.code.clear();
}

async fn pair(env: &Env, name: &str) -> Value {
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    env.call(
        Method::POST,
        "/pair",
        Some(json!({"device_name":name,"platform":"cli","code":code["code"]})),
        201,
    )
    .await
}

#[tokio::test]
async fn pairing_code_is_single_use_and_expires() {
    let env = server().await;
    clear_pair_limit(&env).await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let body = json!({"device_name":"Once","platform":"cli","code":code["code"]});
    env.call(Method::POST, "/pair", Some(body.clone()), 201)
        .await;
    let (status, _, _) = env.call_raw(Method::POST, "/pair", Some(body), &[]).await;
    assert_eq!(status, 400);

    let expired = env.call(Method::POST, "/pairing-codes", None, 201).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("UPDATE pair_codes SET expires_at = 0 WHERE hash = ?")
                .bind(hash(store::field(&expired, "code")))
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
    let (status, _, _) = env
        .call_raw(
            Method::POST,
            "/pair",
            Some(json!({"device_name":"Late","platform":"cli","code":expired["code"]})),
            &[],
        )
        .await;
    assert_eq!(status, 400);
    clear_pair_limit(&env).await;
}

#[tokio::test]
async fn stream_ticket_is_bound_to_target_and_live_device() {
    let env = server().await;
    clear_pair_limit(&env).await;
    let ticket = env
        .call(
            Method::POST,
            "/stream-tickets",
            Some(json!({"target":"stream"})),
            201,
        )
        .await;
    let raw = store::field(&ticket, "ticket").to_owned();
    env.app
        .scope(async || {
            assert!(consume_ticket(&raw, "terminal:trm_x").await.is_err());
            assert!(consume_ticket(&raw, "stream").await.is_ok());
            assert!(consume_ticket(&raw, "stream").await.is_err());
        })
        .await;

    let device = pair(&env, "Doomed").await;
    let ticket = env
        .client
        .post(format!("{}/stream-tickets", env.base))
        .bearer_auth(store::field(&device, "token"))
        .json(&json!({"target":"stream"}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let raw = store::field(&ticket, "ticket").to_owned();
    let id = store::field(&device["device"], "id");
    env.call(Method::DELETE, &format!("/devices/{id}"), None, 204)
        .await;
    env.app
        .scope(async || assert!(consume_ticket(&raw, "stream").await.is_err()))
        .await;
    clear_pair_limit(&env).await;
}

#[tokio::test]
async fn failed_engine_test_never_marks_engine_ready() {
    let env = server().await;
    let wrapper = env.data.join("fake-acp-wrap.py");
    let original = fs::read(&wrapper).unwrap();
    struct Restore(PathBuf, Vec<u8>);
    impl Drop for Restore {
        fn drop(&mut self) {
            fs::write(&self.0, &self.1).unwrap();
        }
    }
    let _restore = Restore(wrapper.clone(), original);
    fs::write(&wrapper, "#!/bin/sh\nexit 1\n").unwrap();

    let (status, _, _) = env
        .call_raw(
            Method::POST,
            "/engines/eng_other/test",
            Some(json!({})),
            &[],
        )
        .await;
    assert_ne!(status, 200);
    let engine = env.call(Method::GET, "/engines/eng_other", None, 200).await;
    assert_eq!(engine["status"], "degraded");
}

#[test]
fn fresh_node_config_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let parse = |extra: &[&str]| {
        let args = ["init", "--data", dir.path().to_str().unwrap()]
            .into_iter()
            .chain(extra.iter().copied())
            .map(String::from);
        node::Args::parse(args).unwrap().config
    };
    let local = parse(&[]);
    assert!(local.terminal.enabled);
    assert_ne!(local.kind.as_deref(), Some("remote"));
    let remote = parse(&["--kind", "remote"]);
    assert_eq!(remote.kind.as_deref(), Some("remote"));
    assert!(!remote.terminal.enabled);
}

#[tokio::test]
async fn raw_tokens_never_reach_sqlite() {
    let env = server().await;
    clear_pair_limit(&env).await;
    let device = pair(&env, "Secret").await;
    let device_token = store::field(&device, "token").to_owned();
    let ticket = env
        .call(
            Method::POST,
            "/stream-tickets",
            Some(json!({"target":"stream"})),
            201,
        )
        .await;
    let ticket = store::field(&ticket, "ticket").to_owned();
    let mut checked = 0;
    for entry in fs::read_dir(&env.data).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("legos-rs.db") {
            continue;
        }
        let bytes = fs::read(entry.path()).unwrap();
        for secret in [&device_token, &ticket, &env.token] {
            assert!(
                !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
                "raw secret found in {name}"
            );
        }
        checked += 1;
    }
    assert!(checked >= 1);
    clear_pair_limit(&env).await;
}
