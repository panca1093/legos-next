use super::*;

#[tokio::test]
async fn f13_mcp_handoff_offer_then_accept_runs_one_issue_on_other_engine() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "F13 Accept"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let fake_agent = env
        .call(
            Method::POST,
            "/engines/eng_fake/agent",
            Some(json!({"space_id": space_id})),
            200,
        )
        .await;
    let fake_agent_id = fake_agent["id"].as_str().unwrap().to_owned();
    assert_eq!(fake_agent["implicit_engine"], "eng_fake");

    let _script = set_fake_script(json!({
        "Fake": [[
            {
                "mcp": "handoff",
                "args": {
                    "engine": "other",
                    "title": "Implement helper",
                    "brief": "Write helper and report back."
                }
            },
            {"text": "Offered handoff to Other."}
        ]],
        "Other": [[
            {
                "mcp": "issue_report",
                "args": {
                    "status": "done",
                    "summary": "Helper implemented on Other."
                }
            }
        ]]
    }));
    env.daemon.invalidate_peers();

    let (st, val, _) = env
        .call_raw(
            Method::POST,
            &format!("/agents/{fake_agent_id}/chat/messages"),
            Some(json!({"text": "Please hand this off to Other"})),
            &[("Idempotency-Key", &store::id("idem"))],
        )
        .await;
    assert_eq!(st, 202, "{val}");
    let mut msgs_before = json!({});
    for _ in 0..80 {
        msgs_before = env
            .call(
                Method::GET,
                &format!("/agents/{fake_agent_id}/chat/messages"),
                None,
                200,
            )
            .await;
        if msgs_before["items"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
        }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // Offering a handoff must not create any goal or issue before human acceptance.
    let goals_before = env
        .call(Method::GET, &format!("/spaces/{space_id}/goals"), None, 200)
        .await;
    assert_eq!(goals_before["items"].as_array().unwrap().len(), 0);
    let issues_before = env
        .call(
            Method::GET,
            &format!("/spaces/{space_id}/issues"),
            None,
            200,
        )
        .await;
    assert_eq!(issues_before["items"].as_array().unwrap().len(), 0);

    let handoffs = env
        .call(
            Method::GET,
            &format!("/handoffs?chat_id={fake_agent_id}"),
            None,
            200,
        )
        .await;
    let list = handoffs["items"].as_array().unwrap();
    assert_eq!(list.len(), 1, "handoffs={handoffs} msgs={msgs_before}");
    let hof = &list[0];
    let hof_id = hof["id"].as_str().unwrap().to_owned();
    assert_eq!(hof["state"], "pending");
    assert_eq!(hof["engine_id"], "eng_other");
    assert!(
        msgs_before["items"].as_array().unwrap().iter().any(|msg| {
            msg["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|part| part["card"] == "handoff" && part["ref"] == hof_id)
        }),
        "chat should contain handoff offer card: {msgs_before}"
    );

    // Accept the handoff -> creates ONE issue assigned to eng_other's implicit agent and runs it.
    let accepted = env
        .call(
            Method::POST,
            &format!("/handoffs/{hof_id}/accept"),
            None,
            202,
        )
        .await;
    assert_eq!(accepted["state"], "accepted");
    let issue_id = accepted["issue_id"].as_str().unwrap().to_owned();

    let mut final_hof = accepted;
    for _ in 0..80 {
        final_hof = env
            .call(Method::GET, &format!("/handoffs/{hof_id}"), None, 200)
            .await;
        if final_hof["issue_status"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        final_hof["issue_status"], "done",
        "handoff issue did not complete: {final_hof}"
    );
    assert_eq!(final_hof["summary"], "Helper implemented on Other.");

    let issues_after = env
        .call(
            Method::GET,
            &format!("/spaces/{space_id}/issues"),
            None,
            200,
        )
        .await;
    let issues = issues_after["items"].as_array().unwrap();
    assert_eq!(issues.len(), 1, "{issues_after}");
    assert_eq!(issues[0]["id"], issue_id);
    assert_eq!(issues[0]["status"], "done");
    let target_agent = env
        .call(
            Method::GET,
            &format!("/agents/{}", issues[0]["agent_id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(target_agent["implicit_engine"], "eng_other");

    let msgs_after = env
        .call(
            Method::GET,
            &format!("/agents/{fake_agent_id}/chat/messages"),
            None,
            200,
        )
        .await;
    assert!(
        msgs_after["items"].as_array().unwrap().iter().any(|msg| {
            msg["parts"].as_array().into_iter().flatten().any(|part| {
                part["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("Helper implemented on Other."))
            })
        }),
        "originating chat should receive handoff report back: {msgs_after}"
    );
}

#[tokio::test]
async fn f13_handoff_decline_creates_nothing() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "F13 Decline"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let fake_agent = env
        .call(
            Method::POST,
            "/engines/eng_fake/agent",
            Some(json!({"space_id": space_id})),
            200,
        )
        .await;
    let fake_agent_id = fake_agent["id"].as_str().unwrap().to_owned();

    let created = env
        .call(
            Method::POST,
            "/handoffs",
            Some(json!({
                "chat_kind": "agent",
                "chat_id": fake_agent_id,
                "space_id": space_id,
                "engine_id": "eng_other",
                "title": "Optional refactor",
                "brief": "Clean up module."
            })),
            201,
        )
        .await;
    let hof_id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["state"], "pending");

    let declined = env
        .call(
            Method::POST,
            &format!("/handoffs/{hof_id}/decline"),
            None,
            200,
        )
        .await;
    assert_eq!(declined["state"], "declined");
    assert!(declined["goal_id"].is_null());
    assert!(declined["issue_id"].is_null());

    // Re-accepting a declined handoff must fail with 409.
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/handoffs/{hof_id}/accept"),
            None,
            &[],
        )
        .await;
    assert_eq!(st, 409);

    let goals = env
        .call(Method::GET, &format!("/spaces/{space_id}/goals"), None, 200)
        .await;
    assert_eq!(goals["items"].as_array().unwrap().len(), 0);
    let issues = env
        .call(
            Method::GET,
            &format!("/spaces/{space_id}/issues"),
            None,
            200,
        )
        .await;
    assert_eq!(issues["items"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn a_handoff_does_not_swap_a_model_the_engine_lacks() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Handoff Model"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let agent = env
        .call(
            Method::POST,
            "/engines/eng_fake/agent",
            Some(json!({"space_id": space_id})),
            200,
        )
        .await;
    // A run that did happen would report done, so only a refused model can fail it.
    let _script = set_fake_script(json!({"Other": [[
        {"mcp": "issue_report", "args": {"status": "done", "summary": "ran anyway"}}
    ]]}));
    env.daemon.invalidate_peers();
    let created = env
        .call(
            Method::POST,
            "/handoffs",
            Some(json!({
                "chat_kind": "agent",
                "chat_id": agent["id"],
                "space_id": space_id,
                "engine_id": "eng_other",
                "model_id": "invented-model",
                "title": "Refactor",
                "brief": "Clean up."
            })),
            201,
        )
        .await;
    let id = created["id"].as_str().unwrap();
    env.call(Method::POST, &format!("/handoffs/{id}/accept"), None, 202)
        .await;
    let mut handoff = json!({});
    for _ in 0..80 {
        handoff = env
            .call(Method::GET, &format!("/handoffs/{id}"), None, 200)
            .await;
        if ["done", "failed", "blocked"].contains(&handoff["issue_status"].as_str().unwrap_or("")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        matches!(handoff["issue_status"].as_str(), Some("failed" | "blocked")),
        "{handoff}"
    );
    assert!(!handoff.to_string().contains("ran anyway"), "{handoff}");
}

#[tokio::test]
async fn f13_engine_without_models_shows_default_only_and_session_model() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "F13 Models"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let fake_agent = env
        .call(
            Method::POST,
            "/engines/eng_fake/agent",
            Some(json!({"space_id": space_id})),
            200,
        )
        .await;
    let fake_agent_id = fake_agent["id"].as_str().unwrap().to_owned();
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(
                json!({"mode": "none", "title": "Model session", "lead_agent_id": &fake_agent_id}),
            ),
            201,
        )
        .await;
    let session_id = session["id"].as_str().unwrap().to_owned();

    let _script = set_fake_script(json!({"Fake": [[{"text": "ok"}]]}));
    env.daemon.invalidate_peers();

    let agent_models = env
        .call(
            Method::GET,
            &format!("/agents/{fake_agent_id}/chat/model"),
            None,
            200,
        )
        .await;
    assert_eq!(agent_models["items"], json!([]));
    assert_eq!(agent_models["current_model_id"], "");

    let session_models = env
        .call(
            Method::GET,
            &format!("/sessions/{session_id}/model"),
            None,
            200,
        )
        .await;
    assert_eq!(session_models["items"], json!([]));
    assert_eq!(session_models["current_model_id"], "");

    // Selecting an invented model must be rejected with 400.
    let (st, _, _) = env
        .call_raw(
            Method::POST,
            &format!("/sessions/{session_id}/model"),
            Some(json!({"model_id": "invented-model"})),
            &[],
        )
        .await;
    assert_eq!(st, 400);
}
