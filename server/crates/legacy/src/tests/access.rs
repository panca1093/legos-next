use super::*;
use crate::chat::{Chat, Kind};

#[tokio::test]
async fn chat_access_overrides_the_workspace_default() {
    let env = server().await;
    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "access"})),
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
            Some(json!({"mode": "none", "title": "access", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    let sid = session["id"].as_str().unwrap().to_owned();
    let path = format!("/sessions/{sid}/access");
    let set_default = async |level: &str| {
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
    let level = async |chat: Chat| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                crate::access::level(&mut db, &chat).await.unwrap()
            })
            .await
    };
    let chat = Chat {
        kind: Kind::Session,
        data: session,
    };

    set_default("plan").await;
    assert_eq!(level(chat.clone()).await, "plan");
    let got = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(
        got,
        json!({"level":"plan","source":"default","default":"plan"})
    );

    let set = env
        .call(
            Method::POST,
            &path,
            Some(json!({"level": "full-access"})),
            200,
        )
        .await;
    assert_eq!(set["source"], "chat");
    assert_eq!(level(chat.clone()).await, "full-access");
    set_default("accept-edits").await;
    assert_eq!(level(chat.clone()).await, "full-access");
    let got = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(
        got,
        json!({"level":"full-access","source":"chat","default":"accept-edits"})
    );

    let issue = Chat {
        kind: Kind::Issue,
        data: json!({"id": "iss_access", "goal_id": "goal_access"}),
    };
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let goal = json!({"id": "goal_access", "space_id": space_id, "session_id": sid});
            store::add(&mut db, "goal", space_id, &goal).await.unwrap();
        })
        .await;
    assert_eq!(level(issue).await, "full-access");

    let (st, _, _) = env
        .call_raw(Method::POST, &path, Some(json!({"level": "root"})), &[])
        .await;
    assert_eq!(st, 400);
    let (st, _, _) = env
        .call_raw(Method::POST, &path, Some(json!({})), &[])
        .await;
    assert_eq!(st, 400);
    let got = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(got["level"], "full-access");
    let planned = env
        .call(Method::POST, &path, Some(json!({"level": "plan"})), 200)
        .await;
    assert_eq!(planned["level"], "plan");
    assert_eq!(level(chat.clone()).await, "plan");
    let cleared = env
        .call(Method::POST, &path, Some(json!({"level": null})), 200)
        .await;
    assert_eq!(cleared["source"], "default");
    assert_eq!(level(chat).await, "accept-edits");

    let goal_level = async |goal: Value| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let id = goal["id"].as_str().unwrap().to_owned();
                store::add(&mut db, "goal", space_id, &goal).await.unwrap();
                let issue = Chat {
                    kind: Kind::Issue,
                    data: json!({"id": "iss_x", "goal_id": id}),
                };
                crate::access::level(&mut db, &issue).await.unwrap()
            })
            .await
    };
    env.call(
        Method::POST,
        &format!("/agents/{agent_id}/chat/access"),
        Some(json!({"level": "plan"})),
        200,
    )
    .await;
    let handoff =
        json!({"id": "goal_agent", "space_id": space_id, "agent_chat_agent_id": agent_id});
    assert_eq!(goal_level(handoff).await, "plan");
    let no_chat = json!({"id": "goal_no_chat", "space_id": space_id});
    assert_eq!(goal_level(no_chat).await, "accept-edits");
    let orphan =
        json!({"id": "goal_orphan", "space_id": space_id, "agent_chat_agent_id": "agt_gone"});
    assert_eq!(goal_level(orphan).await, "accept-edits");
}

#[tokio::test]
async fn agent_and_session_chats_have_their_own_access() {
    let env = server().await;
    let agent_id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "access-chats", "agent_ids": [&agent_id], "lead_agent_id": &agent_id})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode": "none", "title": "Access session", "lead_agent_id": &agent_id})),
            201,
        )
        .await;
    let session_id = session["id"].as_str().unwrap();
    for path in [
        format!("/agents/{agent_id}/chat/access"),
        format!("/sessions/{session_id}/access"),
    ] {
        let got = env.call(Method::GET, &path, None, 200).await;
        assert_eq!(got["source"], "default");
        let set = env
            .call(
                Method::POST,
                &path,
                Some(json!({"level": "full-access"})),
                200,
            )
            .await;
        assert_eq!(set["level"], "full-access");
        let got = env.call(Method::GET, &path, None, 200).await;
        assert_eq!(got["source"], "chat");
    }
    let (st, _, _) = env
        .call_raw(Method::GET, "/agents/agt_missing/chat/access", None, &[])
        .await;
    assert_eq!(st, 404);

    let weak = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Weak", "role": "B", "engine_id": "eng_askmode"})),
            201,
        )
        .await;
    let (st, body, _) = env
        .call_raw(
            Method::POST,
            &format!("/agents/{}/chat/access", weak["id"].as_str().unwrap()),
            Some(json!({"level": "plan"})),
            &[],
        )
        .await;
    assert_eq!(st, 422);
    assert_eq!(body["code"], "engine_unsupported");
}
