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
}
