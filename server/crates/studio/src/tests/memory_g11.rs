use super::*;

async fn completed(env: &Env, path: &str, at_least: usize) -> Vec<Value> {
    wait_for(
        || async {
            env.call(Method::GET, path, None, 200).await["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["author"]["kind"] == "agent" && item["state"] == "completed")
                .count()
                >= at_least
        },
        "fakeengine memory turn",
    )
    .await;
    env.call(Method::GET, path, None, 200).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["author"]["kind"] == "agent" && item["state"] == "completed")
        .cloned()
        .collect()
}

async fn memory_items(env: &Env, query: &str) -> Vec<Value> {
    env.call(Method::GET, &format!("/memory?{query}"), None, 200)
        .await["items"]
        .as_array()
        .unwrap()
        .clone()
}

pub(super) async fn pin(env: &Env, id: &str) -> String {
    let path = format!("/memory/{id}");
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let (status, result, new_etag) = env
        .call_raw(
            Method::PATCH,
            &path,
            Some(json!({"pinned": true})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200, "{result}");
    new_etag.unwrap()
}

#[tokio::test]
async fn g11_memory_fakeengine_reflection_sharing_and_promotion() {
    let env = server().await;
    let (space, kai, tess, session) = setup_proposal_session(&env).await;
    let script = set_fake_script(json!({
        "Kai": [[
            {"mcp":"memory_save","args":{"title":"Private ancestry technique","body":"Check branch ancestry before opening a parallel PR."}},
            {"mcp":"memory_save","args":{"scope":"space","title":"Owner's PR rule","body":"Update the existing PR branch for review fixes.","evidence":{"kind":"owner"}}},
            {"mcp":"memory_save","args":{"scope":"space","title":"Unverified squash convention","body":"Always squash merges.","evidence":{"kind":"project","reference":"absent.md"}}},
            {"text":"Work done"}
        ]],
        "Tess": [[{"text":"No lesson"}]]
    }));
    let log = script.path().join("memory-prompts.jsonl");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &log) };
    probe_proposal_engines(&env).await;

    send_session_msg(
        &env,
        &session,
        "learning",
        "Remember for this space: Update the existing PR branch for review fixes.",
    )
    .await;
    let path = format!("/sessions/{session}/messages");
    let messages = completed(&env, &path, 1).await;
    let receipt = &messages[0]["memory"];
    assert_eq!(receipt["learning"], "saved");
    assert_eq!(receipt["writes"].as_array().unwrap().len(), 3);
    assert_eq!(
        prompt_lines(&log).len(),
        1,
        "reflection runs in the existing turn"
    );

    let private_query = format!("scope=agent&scope_id={kai}");
    let shared_query = format!("scope=space&scope_id={space}");
    let private = memory_items(&env, &private_query).await;
    let shared = memory_items(&env, &shared_query).await;
    let reviews = memory_items(&env, &format!("review=pending&{shared_query}")).await;
    assert_eq!(private.len(), 1);
    assert_eq!(shared.len(), 1);
    assert_eq!(reviews.len(), 1);
    let note = &private[0];
    assert_eq!(note["saved_by"], format!("agent:{kai}"));
    assert_eq!(note["source"]["chat_id"], session);
    assert_eq!(note["source"]["turn_id"], messages[0]["id"]);
    assert_eq!(shared[0]["evidence"]["kind"], "owner");
    assert_eq!(
        shared[0]["title"],
        "Update the existing PR branch for review fixes."
    );
    assert_eq!(reviews[0]["evidence"]["kind"], "unverified");

    let review = format!("/memory/{}/review", reviews[0]["id"].as_str().unwrap());
    env.call(
        Method::POST,
        &review,
        Some(json!({"decision":"reject"})),
        200,
    )
    .await;
    assert!(
        memory_items(&env, &format!("review=pending&{shared_query}"))
            .await
            .is_empty()
    );
    assert_eq!(memory_items(&env, &shared_query).await.len(), 1);

    let note_id = note["id"].as_str().unwrap();
    let original_shared = shared[0]["id"].as_str().unwrap();
    let etag = pin(&env, note_id).await;
    pin(&env, original_shared).await;
    let second_session = env
        .call(
            Method::POST,
            &format!("/spaces/{space}/sessions"),
            Some(json!({
                "title":"Recall","mode":"none","lead_agent_id":tess
            })),
            201,
        )
        .await;
    let second = second_session["id"].as_str().unwrap();
    let second_path = format!("/sessions/{second}/messages");
    send_session_msg(&env, second, "recall-before", "Recall lessons").await;
    let second_messages = completed(&env, &second_path, 1).await;
    let memory = &second_messages[0]["memory"];
    assert_eq!(memory["learning"], "none");
    assert_eq!(memory["included"].as_array().unwrap().len(), 1);
    assert_eq!(memory["included"][0]["note_id"], original_shared);
    let first_prompts = prompt_lines(&log);
    assert!(first_prompts[0].contains("Before finishing meaningful work"));
    assert!(first_prompts[1].contains("Update the existing PR branch for review fixes."));
    assert!(!first_prompts[1].contains("Owner's PR rule"));
    assert!(!first_prompts[1].contains("Private ancestry technique"));
    assert!(!first_prompts[1].contains("Unverified squash convention"));

    let other = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Other memory space"})),
            201,
        )
        .await;
    let other_id = other["id"].as_str().unwrap();
    let destination = format!("/memory/{note_id}/promote");
    let (status, _, _) = env
        .call_raw(
            Method::POST,
            &destination,
            Some(json!({"space_id":space})),
            &[("If-Match", "\"1\"")],
        )
        .await;
    assert_eq!(status, 412);
    assert_eq!(memory_items(&env, &private_query).await.len(), 1);
    env.call(Method::DELETE, &format!("/spaces/{other_id}"), None, 204)
        .await;
    let (status, _, _) = env
        .call_raw(
            Method::POST,
            &destination,
            Some(json!({"space_id":other_id})),
            &[("If-Match", &etag)],
        )
        .await;
    assert_eq!(status, 404);
    env.app.scope(async || {
        let mut db = store::connection().await.unwrap();
        let rowid: i64 = sqlx::query_scalar("SELECT rowid FROM entities WHERE id=?")
            .bind(note_id)
            .fetch_one(&mut *db)
            .await
            .unwrap();
        let mut vector = vec![0.0; crate::embed::DIMS];
        vector[0] = 1.0;
        vecmem::index(&mut db, rowid, &format!("agent:{kai}"), &vector).await.unwrap();
        sqlx::query("CREATE TRIGGER fail_memory_publish BEFORE INSERT ON events WHEN NEW.type = 'memory.saved' BEGIN SELECT RAISE(ABORT, 'injected publish failure'); END")
            .execute(&mut *db)
            .await
            .unwrap();
    }).await;
    let (status, _, _) = env
        .call_raw(
            Method::POST,
            &destination,
            Some(json!({"space_id":space})),
            &[("If-Match", &etag)],
        )
        .await;
    env.app.scope(async || {
        let mut db = store::connection().await.unwrap();
        sqlx::query("DROP TRIGGER fail_memory_publish").execute(&mut *db).await.unwrap();
        let vector_scope: String = sqlx::query_scalar("SELECT scope_key FROM memory_vec WHERE note_id = (SELECT rowid FROM entities WHERE id = ?)")
            .bind(note_id).fetch_one(&mut *db).await.unwrap();
        assert_eq!(vector_scope, format!("agent:{kai}"));
    }).await;
    assert_eq!(status, 500);
    assert_eq!(memory_items(&env, &private_query).await.len(), 1);
    assert_eq!(memory_items(&env, &shared_query).await.len(), 1);

    for _ in 0..2 {
        let (status, moved, _) = env
            .call_raw(
                Method::POST,
                &destination,
                Some(json!({"space_id":space})),
                &[("If-Match", &etag)],
            )
            .await;
        assert_eq!(status, 200, "{moved}");
        assert_eq!(moved["id"], note_id);
        assert_eq!(moved["saved_by"], format!("agent:{kai}"));
        assert_eq!(moved["promoted_from"], format!("agent:{kai}"));
        assert!(moved["source"].is_null());
    }
    assert!(memory_items(&env, &private_query).await.is_empty());
    assert_eq!(memory_items(&env, &shared_query).await.len(), 2);

    send_session_msg(&env, second, "recall-after", "Recall shared lessons again").await;
    let after = completed(&env, &second_path, 2).await;
    assert!(
        after[1]["memory"]["included"]
            .as_array()
            .unwrap()
            .iter()
            .any(|note| note["note_id"] == note_id)
    );
    assert!(prompt_lines(&log)[2].contains("Private ancestry technique"));

    fs::write(
        script.path().join("script.json"),
        json!({"Kai": [[{"text":"Checked memory"}]], "Tess": [[{"text":"Checked memory"}]]})
            .to_string(),
    )
    .unwrap();
    let elsewhere = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({
                "name":"Cross-space recall check","agent_ids":[kai,tess],"lead_agent_id":kai
            })),
            201,
        )
        .await;
    let elsewhere_id = elsewhere["id"].as_str().unwrap();
    for (space_id, agent, expected) in [
        (space.as_str(), &kai, true),
        (elsewhere_id, &kai, false),
        (elsewhere_id, &tess, false),
    ] {
        let check = env
            .call(
                Method::POST,
                &format!("/spaces/{space_id}/sessions"),
                Some(json!({"title":"Check promotion recall","mode":"none","lead_agent_id":agent})),
                201,
            )
            .await;
        let id = check["id"].as_str().unwrap();
        send_session_msg(&env, id, id, "Recall the private ancestry technique").await;
        completed(&env, &format!("/sessions/{id}/messages"), 1).await;
        assert_eq!(
            prompt_lines(&log)
                .last()
                .unwrap()
                .contains("- Private ancestry technique:"),
            expected
        );
    }

    for title in ["Pinned one", "Pinned two"] {
        env.call(
            Method::POST,
            "/memory",
            Some(json!({"scope":"space","scope_id":space,"title":title,"body":"é".repeat(2000),"pinned":true})),
            201,
        ).await;
    }
    send_session_msg(&env, second, "recall-cap", "Recall the long pinned lessons").await;
    let capped = completed(&env, &second_path, 3).await;
    let included = capped[2]["memory"]["included"].as_array().unwrap();
    assert_eq!(included.last().unwrap()["partial"], true);
    assert_eq!(
        included
            .iter()
            .filter(|note| note["partial"] == true)
            .count(),
        1
    );
    let prompt: Value = serde_json::from_str(prompt_lines(&log).last().unwrap()).unwrap();
    let text: String = prompt["prompt"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    let start = text.find("Memory (saved notes:").unwrap();
    let end = text[start..].find("</memory>\n").unwrap() + start + "</memory>\n".len();
    assert!((5998..=6000).contains(&(end - start)));
}

#[tokio::test]
async fn g11_memory_fakeengine_outcomes_and_goal_gates() {
    let env = server().await;
    let (space, kai, _, session) = setup_proposal_session(&env).await;
    let fixture = set_fake_script(json!({"Kai": [[
        {"mcp":"memory_save","args":{"title":"Goal lesson","body":"Wait for durable proof."}},
        {"mcp":"memory_save","args":{"scope":"space","title":"Share after approval","body":"A convention to review."}},
        {"mcp":"memory_save","args":{"scope":"space","title":"Share after goal","body":"A second convention to review."}},
        {"text":"Goal worked"}
    ],[
        {"mcp":"memory_save","args":{"title":"Denied lesson","body":"Access check."}},
        {"text":"No write"}
    ]], "Failure": [[{"mcp":"memory_save","args":{"body":"Missing title"}},{"text":"Invalid write"}]],
    "Disabled": [[{"mcp":"memory_save","args":{"title":"Disabled lesson","body":"Disabled"}},{"text":"Disabled work"}]],
    "Unavailable": [[{"mcp":"memory_save","args":{"title":"Unavailable lesson","body":"Unavailable"}},{"text":"Unavailable work"}]]
    }));
    let log = fixture.path().join("outcomes.jsonl");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &log) };
    probe_proposal_engines(&env).await;
    env.call(
        Method::POST,
        "/engines/eng_sse_only/test",
        Some(json!({})),
        200,
    )
    .await;
    let goal = store::id("gol");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut data, _) = store::get(&mut db, "session", &session).await.unwrap();
            data["goal_id"] = json!(goal);
            store::save(&mut db, &data).await.unwrap();
            store::add(
                &mut db,
                "goal",
                &space,
                &json!({"id":goal,"space_id":space,"status":"running"}),
            )
            .await
            .unwrap();
        })
        .await;
    send_session_msg(&env, &session, "goal-lesson", "Finish the goal").await;
    let path = format!("/sessions/{session}/messages");
    let message = &completed(&env, &path, 1).await[0];
    assert_eq!(message["memory"]["learning"], "pending");
    let private_query = format!("scope=agent&scope_id={kai}");
    let shared_query = format!("scope=space&scope_id={space}");
    let memory = memory_items(&env, &private_query).await;
    assert_eq!(memory[0]["state"], "pending");
    let reviews = memory_items(&env, &format!("review=pending&{shared_query}")).await;
    assert_eq!(reviews.len(), 2);
    let first = format!("/memory/{}/review", reviews[0]["id"].as_str().unwrap());
    let second = format!("/memory/{}/review", reviews[1]["id"].as_str().unwrap());
    let approved = env
        .call(
            Method::POST,
            &first,
            Some(json!({"decision":"approve"})),
            200,
        )
        .await;
    assert_eq!(approved["state"], "pending");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut data, _) = store::get(&mut db, "goal", &goal).await.unwrap();
            data["status"] = json!("done");
            store::save(&mut db, &data).await.unwrap();
            crate::memory::of(&env.daemon).settle(&goal, true).await;
        })
        .await;
    let settled = memory_items(&env, &private_query).await;
    assert_eq!(settled[0]["state"], "saved");
    assert_eq!(settled[0]["goal_id"], goal);
    assert_eq!(settled[0]["source"], memory[0]["source"]);
    assert_eq!(memory_items(&env, &shared_query).await.len(), 1);
    let approved = env
        .call(
            Method::POST,
            &second,
            Some(json!({"decision":"approve"})),
            200,
        )
        .await;
    assert_eq!(approved["state"], "saved");
    assert_eq!(memory_items(&env, &shared_query).await.len(), 2);

    env.call(
        Method::POST,
        &format!("/sessions/{session}/access"),
        Some(json!({"level":"plan"})),
        200,
    )
    .await;
    send_session_msg(&env, &session, "denied-lesson", "Inspect the result").await;
    let denied = completed(&env, &path, 2).await;
    assert_eq!(denied[1]["memory"]["learning"], "denied");
    assert_eq!(memory_items(&env, &private_query).await.len(), 1);

    for (name, engine, enabled, outcome) in [
        ("Failure", "eng_fake", true, "failed"),
        ("Disabled", "eng_fake", false, "disabled"),
        ("Unavailable", "eng_sse_only", true, "unavailable"),
    ] {
        let agent = env
            .call(
                Method::POST,
                "/agents",
                Some(json!({"name":name,"role":"reviewer","engine_id":engine,"memory_on":enabled})),
                201,
            )
            .await;
        let path = format!("/agents/{}/chat/messages", agent["id"].as_str().unwrap());
        let (status, response, _) = env
            .call_raw(
                Method::POST,
                &path,
                Some(json!({"text":"Review"})),
                &[("Idempotency-Key", name)],
            )
            .await;
        assert_eq!(status, 202, "{response}");
        let messages = completed(&env, &path, 1).await;
        assert_eq!(
            messages[0]["memory"]["learning"], outcome,
            "{name}: {messages:?}"
        );
        assert!(
            messages[0]["memory"]["writes"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(prompt_lines(&log).len(), 5);

    let (space, kai, _, session) = setup_proposal_session(&env).await;
    let goal = store::id("gol");
    env.app.scope(async || {
        let mut db = store::connection().await.unwrap();
        let (mut data, _) = store::get(&mut db, "session", &session).await.unwrap();
        data["goal_id"] = json!(goal);
        store::save(&mut db, &data).await.unwrap();
        store::add(
            &mut db,
            "goal",
            &space,
            &json!({"id":goal,"space_id":space,"status":"running","session_id":session,"title":"Discard notes"}),
        ).await.unwrap();
    }).await;
    send_session_msg(&env, &session, "discard-lesson", "Do unfinished work").await;
    let messages = completed(&env, &format!("/sessions/{session}/messages"), 1).await;
    assert_eq!(messages[0]["memory"]["learning"], "pending");
    let private = format!("scope=agent&scope_id={kai}");
    let shared = format!("scope=space&scope_id={space}");
    assert_eq!(memory_items(&env, &private).await.len(), 1);
    let proposals = memory_items(&env, &format!("review=pending&{shared}")).await;
    assert_eq!(proposals.len(), 2);
    env.call(
        Method::POST,
        &format!("/goals/{goal}/cancel"),
        Some(json!({})),
        202,
    )
    .await;
    assert!(memory_items(&env, &private).await.is_empty());
    assert!(memory_items(&env, &shared).await.is_empty());
    assert!(
        memory_items(&env, &format!("review=pending&{shared}"))
            .await
            .is_empty()
    );
    for proposal in proposals {
        let id = proposal["id"].as_str().unwrap();
        env.call(
            Method::POST,
            &format!("/memory/{id}/review"),
            Some(json!({"decision":"approve"})),
            409,
        )
        .await;
    }
    assert_eq!(prompt_lines(&log).len(), 6);
}

#[tokio::test]
async fn g11_memory_fakeengine_checks_committed_project_evidence() {
    let env = server().await;
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let lesson = "Run cargo test --locked";
    let fixture = set_fake_script(json!({"Kai": [[
        {"mcp":"memory_save","args":{"scope":"space","title":"Test command","body":lesson,"evidence":{"kind":"project","reference":"TESTING.md"}}},
        {"mcp":"memory_save","args":{"scope":"space","title":"Partial evidence","body":"TODO: skip tests","evidence":{"kind":"project","reference":"NOTES.md"}}},
        {"mcp":"memory_save","args":{"scope":"space","title":"Uncommitted command","body":"Run cargo test --release","evidence":{"kind":"project","reference":"TESTING.md"}}},
        {"text":"Checked project evidence"}
    ]]}));
    let repo = fixture.path().join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("NOTES.md"), "Rejected ideas\nTODO: skip tests\n").unwrap();
    fs::write(repo.join("TESTING.md"), format!("{lesson}\n")).unwrap();
    for args in [
        &["init", "-b", "main"][..],
        &["add", "TESTING.md", "NOTES.md"],
        &["commit", "-m", "Document how to test"],
    ] {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.test"])
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    fs::write(repo.join("TESTING.md"), "Run cargo test --release\n").unwrap();
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space}/sources"),
            Some(json!({"kind":"repo","name":"Source","path":repo})),
            201,
        )
        .await;
    let session = env.call(
        Method::POST,
        &format!("/spaces/{space}/sessions"),
        Some(json!({"mode":"checkout","source_id":source["id"],"branch":"main","lead_agent_id":kai})),
        201,
    ).await;
    let id = session["id"].as_str().unwrap();
    probe_proposal_engines(&env).await;
    send_session_msg(
        &env,
        id,
        "project-evidence-lesson",
        "Learn the testing rules",
    )
    .await;
    completed(&env, &format!("/sessions/{id}/messages"), 1).await;
    let scope = format!("scope=space&scope_id={space}");
    let saved = memory_items(&env, &scope).await;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["body"], lesson);
    assert_eq!(saved[0]["title"], lesson);
    let evidence = &saved[0]["evidence"];
    assert_eq!(evidence["kind"], "project");
    let (commit, path) = evidence["reference"]
        .as_str()
        .unwrap()
        .split_once(':')
        .unwrap();
    assert_eq!(path, "TESTING.md");
    assert_eq!(commit.len(), 40);
    let reviews = memory_items(&env, &format!("review=pending&{scope}")).await;
    assert_eq!(reviews.len(), 2);
    assert!(
        reviews
            .iter()
            .any(|note| note["title"] == "Partial evidence")
    );
    assert!(
        reviews
            .iter()
            .any(|note| note["title"] == "Uncommitted command")
    );
}
