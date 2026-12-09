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
}
