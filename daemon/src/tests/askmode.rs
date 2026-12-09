use laravel::db::sqlx::Connection;

use super::*;
use crate::chat::{Chat, Kind};

fn chat(kind: Kind, data: Value) -> Chat {
    Chat { kind, data }
}

fn engine(read_only: bool) -> acp::Engine {
    acp::Engine {
        key: "x".into(),
        name: "X".into(),
        command: "true".into(),
        args: vec![],
        read_only: Some(read_only),
        custom: true,
    }
}

#[test]
fn issue_chats_stay_strict_on_engines_without_read_only() {
    let weak = engine(false);
    let agent = chat(Kind::Agent, json!({"id": "a"}));
    let goals = chat(Kind::Goals, json!({"id": "g"}));
    let review = chat(Kind::Issue, json!({"id": "i", "kind": "review"}));
    let edit = chat(Kind::Issue, json!({"id": "i", "kind": "edit"}));
    for ask in [&agent, &goals] {
        assert!(!crate::turn::strict_read_only(ask, &weak, false));
        assert!(crate::turn::ask_mode(ask, &weak));
    }
    assert!(crate::turn::strict_read_only(&review, &weak, false));
    assert!(!crate::turn::ask_mode(&review, &weak));
    assert!(!crate::turn::strict_read_only(&edit, &weak, false));
    assert!(crate::turn::strict_read_only(&agent, &weak, true));
    assert!(crate::turn::strict_read_only(&agent, &engine(true), false));
    assert!(
        crate::turn::can_start(&weak, crate::turn::strict_read_only(&agent, &weak, false)).is_ok()
    );
    let err = crate::turn::can_start(&weak, crate::turn::strict_read_only(&review, &weak, false))
        .unwrap_err();
    assert_eq!(err.1, "engine_unsupported");
}

#[tokio::test]
async fn agent_chat_runs_on_engine_without_read_only() {
    let env = server().await;
    let _script = set_fake_script(json!({"Ask": [[{"text": "hi"}]]}));
    let agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Ask", "role": "B", "engine_id": "eng_askmode"})),
            201,
        )
        .await;
    let id = agent["id"].as_str().unwrap();
    let (st, val, _) = env
        .call_raw(
            Method::POST,
            &format!("/agents/{id}/chat/messages"),
            Some(json!({"text": "hello"})),
            &[("Idempotency-Key", &store::id("idem"))],
        )
        .await;
    assert_eq!(st, 202, "{val}");
    env.runs_of(id, 1).await;
}

#[tokio::test]
async fn ask_mode_mutations_wait_for_the_user_even_with_access_none() {
    let env = server().await;
    let daemon = env.daemon.clone();
    let weak = engine(false);
    let strict = engine(true);
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "ask"})), 201)
        .await;
    let agent_id = env.new_skill_agent(&[]).await;
    let (_, _, etag) = env
        .call_raw(
            Method::GET,
            &format!("/spaces/{}", space["id"].as_str().unwrap()),
            None,
            &[],
        )
        .await;
    env.call_raw(
        Method::PATCH,
        &format!("/spaces/{}", space["id"].as_str().unwrap()),
        Some(json!({"agent_ids": [agent_id]})),
        &[("If-Match", etag.as_deref().unwrap())],
    )
    .await;
    let mut agent = env
        .call(Method::GET, &format!("/agents/{agent_id}"), None, 200)
        .await;
    agent["access"] = json!("none");
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{}/sessions", space["id"].as_str().unwrap()),
            Some(json!({"mode": "none", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let chat = chat(Kind::Agent, session);
    let params = json!({
        "toolCall": {"kind": "edit", "title": "edit file", "rawInput": {}},
        "options": [
            {"optionId": "allow_once", "kind": "allow_once"},
            {"optionId": "reject_once", "kind": "reject_once"}
        ]
    });
    let (_, _, level_etag) = env
        .call_raw(Method::GET, "/workspace/settings", None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        "/workspace/settings",
        Some(json!({"default_policy": "full-access"})),
        &[("If-Match", level_etag.as_deref().unwrap())],
    )
    .await;
    let (ask, strict_res) = env
        .app
        .scope(async || {
            let ask = tokio::time::timeout(
                Duration::from_millis(500),
                crate::permission::request(&daemon, &chat, &agent, &weak, &params),
            )
            .await;
            let strict_res = crate::permission::request(&daemon, &chat, &agent, &strict, &params)
                .await
                .unwrap();
            (ask, strict_res)
        })
        .await;
    assert!(
        ask.is_err(),
        "ask mode must wait for a human answer: {ask:?}"
    );
    assert_eq!(strict_res["outcome"]["optionId"], "reject_once");
    let (_, _, level_etag) = env
        .call_raw(Method::GET, "/workspace/settings", None, &[])
        .await;
    env.call_raw(
        Method::PATCH,
        "/workspace/settings",
        Some(json!({"default_policy": "accept-edits"})),
        &[("If-Match", level_etag.as_deref().unwrap())],
    )
    .await;
}

#[tokio::test]
async fn ask_mode_rejects_acp_file_writes() {
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("probe.txt");
    std::fs::write(&probe, "hello").unwrap();
    let weak = engine(false);
    let agent_chat = chat(Kind::Agent, json!({"id": "a"}));
    assert!(crate::turn::ask_mode(&agent_chat, &weak));
    let fs_read_only =
        crate::turn::strict_read_only(&agent_chat, &weak, false) || agent_chat.read_only();
    assert!(fs_read_only);

    let read = crate::turn::file_request(
        dir.path(),
        "fs/read_text_file",
        &json!({"path": "probe.txt"}),
        fs_read_only,
    )
    .await
    .unwrap();
    assert_eq!(read["content"], "hello");

    let target = dir.path().join("blocked.txt");
    let write = crate::turn::file_request(
        dir.path(),
        "fs/write_text_file",
        &json!({"path": "blocked.txt", "content": "nope"}),
        fs_read_only,
    )
    .await;
    assert!(write.is_err(), "ask mode must reject fs/write_text_file");
    assert!(!target.exists());
}

#[tokio::test]
async fn ask_mode_ignores_remembered_rules_and_cannot_remember() {
    let env = server().await;
    let daemon = env.daemon.clone();
    let weak = engine(false);
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "ask-rule"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent_id = env.new_skill_agent(&[]).await;
    let agent = env
        .call(Method::GET, &format!("/agents/{agent_id}"), None, 200)
        .await;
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
    let chat = chat(Kind::Agent, session);
    let raw_input = json!({"command": "echo hi"});
    let fingerprint = crate::http::device::hash(
        &json!([
            agent_id,
            chat.space(),
            chat.data["source_id"],
            weak.probe_key(),
            raw_input
        ])
        .to_string(),
    );
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            store::add(
                &mut tx,
                "rule",
                &fingerprint,
                &json!({"id": store::id("rul"), "fingerprint": fingerprint, "pattern": "echo hi"}),
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        })
        .await;

    let params = json!({
        "toolCall": {"kind": "execute", "title": "echo hi", "rawInput": raw_input},
        "options": [
            {"optionId": "allow_once", "kind": "allow_once"},
            {"optionId": "reject_once", "kind": "reject_once"}
        ]
    });
    let timed_out = env
        .app
        .scope(async || {
            tokio::time::timeout(
                Duration::from_millis(500),
                crate::permission::request(&daemon, &chat, &agent, &weak, &params),
            )
            .await
        })
        .await;
    assert!(
        timed_out.is_err(),
        "ask mode must prompt even when a remembered rule exists: {timed_out:?}"
    );
    let pending = env
        .call(Method::GET, "/permissions?state=pending", None, 200)
        .await;
    let perm = pending["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["session_id"] == chat.id())
        .expect("pending permission created for ask-mode execute");
    assert_eq!(perm["can_remember"], false);
}
