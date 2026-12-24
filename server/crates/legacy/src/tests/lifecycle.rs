use super::*;

#[tokio::test]
async fn g11_restore_reinstates_only_valid_unchanged_reporting_lines() {
    let env = server().await;
    let create = |name, manager| {
        env.call(
            Method::POST,
            "/agents",
            Some(json!({"name":name,"engine_id":"eng_fake","reports_to":manager})),
            201,
        )
    };
    let top = create("Top", "human").await;
    let top_id = store::field(&top, "id");
    let manager = create("Manager", top_id).await;
    let manager_id = store::field(&manager, "id");
    let retained = create("Retained", manager_id).await;
    let revised = create("Revised", manager_id).await;
    let revise_path = format!("/agents/{}", store::field(&revised, "id"));
    let retained_path = format!("/agents/{}", store::field(&retained, "id"));
    let manager_path = format!("/agents/{manager_id}");
    let top_path = format!("/agents/{top_id}");

    for path in [&manager_path, &top_path] {
        env.call(Method::POST, &format!("{path}/archive"), None, 200)
            .await;
    }
    let (_, fallback, etag) = env.call_raw(Method::GET, &revise_path, None, &[]).await;
    assert_eq!(fallback["reports_to"], "human");
    let (status, _, _) = env
        .call_raw(
            Method::PATCH,
            &revise_path,
            Some(json!({"reports_to":"human"})),
            &[("if-match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);

    env.call(Method::POST, &format!("{top_path}/restore"), None, 200)
        .await;
    assert_eq!(
        env.call(Method::GET, &retained_path, None, 200).await["reports_to"],
        top_id
    );
    env.call(Method::POST, &format!("{manager_path}/restore"), None, 200)
        .await;
    assert_eq!(
        env.call(Method::GET, &retained_path, None, 200).await["reports_to"],
        manager_id
    );
    assert_eq!(
        env.call(Method::GET, &revise_path, None, 200).await["reports_to"],
        "human"
    );

    for path in [&top_path, &manager_path] {
        env.call(Method::POST, &format!("{path}/archive"), None, 200)
            .await;
    }
    env.call(Method::POST, &format!("{top_path}/restore"), None, 200)
        .await;
    let (_, _, etag) = env.call_raw(Method::GET, &top_path, None, &[]).await;
    let retained_id = store::field(&retained, "id");
    let (status, _, _) = env
        .call_raw(
            Method::PATCH,
            &top_path,
            Some(json!({"reports_to":retained_id})),
            &[("if-match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);
    env.call(Method::POST, &format!("{manager_path}/restore"), None, 200)
        .await;
    assert_eq!(
        env.call(Method::GET, &retained_path, None, 200).await["reports_to"],
        "human"
    );
}

#[tokio::test]
async fn g11_routine_owner_can_archive_but_cannot_be_deleted() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Schedules"})),
            201,
        )
        .await;
    let id = env.new_skill_agent(&[]).await;
    let path = format!("/agents/{id}");
    let routine = env
        .call(
            Method::POST,
            &format!("/spaces/{}/routines", store::field(&space, "id")),
            Some(json!({"agent_id":id,"title":"Review","cron":"0 8 * * 1","enabled":false})),
            201,
        )
        .await;
    env.call(Method::POST, &format!("{path}/archive"), None, 200)
        .await;
    env.call(Method::DELETE, &format!("{path}?confirm=true"), None, 409)
        .await;
    let routine_path = format!("/routines/{}", store::field(&routine, "id"));
    let (_, saved, etag) = env.call_raw(Method::GET, &routine_path, None, &[]).await;
    assert_eq!(saved["agent_id"], id);
    let replacement = env.new_skill_agent(&[]).await;
    let (status, updated, _) = env
        .call_raw(
            Method::PATCH,
            &routine_path,
            Some(json!({"agent_id":replacement})),
            &[("if-match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(updated["agent_id"], replacement);
    env.call(Method::DELETE, &format!("{path}?confirm=true"), None, 204)
        .await;
}

#[tokio::test]
async fn g11_archive_restore_and_purge_only_private_memory() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    let path = format!("/agents/{id}");
    let folder = env.data.join("agents").join(&id);
    let initial = fs::read(folder.join("SOUL.md")).unwrap();
    let private = env
        .call(
            Method::POST,
            "/memory",
            Some(json!({"scope":"agent","scope_id":id,"title":"Private","body":"Check ancestry."})),
            201,
        )
        .await;
    let shared = env
        .call(
            Method::POST,
            "/memory",
            Some(json!({"scope":"user","title":"Shared","body":"Keep it simple."})),
            201,
        )
        .await;
    let (private_row, shared_row, run) = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let mut rows = Vec::new();
            for item in [&private, &shared] {
                let (row, scope): (i64, String) =
                    sqlx::query_as("SELECT rowid,parent FROM entities WHERE id=?")
                        .bind(store::field(item, "id"))
                        .fetch_one(&mut *db)
                        .await
                        .unwrap();
                crate::vecmem::index(&mut db, row, &scope, &[1.0; 384])
                    .await
                    .unwrap();
                rows.push(row);
            }
            let run = store::save_run(
                &mut db,
                None,
                None,
                &id,
                "user",
                "fake",
                Some("end_turn"),
                None,
                &[],
                1,
            )
            .await
            .unwrap();
            (rows[0], rows[1], run)
        })
        .await;
    let note = format!("/memory/{}", private["id"].as_str().unwrap());
    env.call(Method::DELETE, &path, None, 409).await;
    env.call(Method::GET, &format!("{path}/chat"), None, 200)
        .await;
    for restore in [true, false] {
        let archived = env
            .call(Method::POST, &format!("{path}/archive"), None, 200)
            .await;
        assert_eq!(archived["archived"], true);
        assert_eq!(
            env.call(Method::GET, "/agents", None, 200).await["items"],
            json!([])
        );
        assert_eq!(
            env.call(Method::GET, "/agents?archived=true", None, 200)
                .await["items"][0]["id"],
            id
        );
        env.call(Method::GET, &format!("{path}/chat/messages"), None, 200)
            .await;
        let (status, _, _) = env
            .call_raw(
                Method::POST,
                &format!("{path}/chat/messages"),
                Some(json!({"text":"blocked"})),
                &[("idempotency-key", &store::id("g11"))],
            )
            .await;
        assert_eq!(status, 404);
        env.call(Method::GET, &note, None, 200).await;
        env.call(Method::DELETE, &path, None, 409).await;
        if restore {
            let restored = env
                .call(Method::POST, &format!("{path}/restore"), None, 200)
                .await;
            assert_eq!(restored["id"], id);
            assert_eq!(restored["archived"], false);
            assert_eq!(fs::read(folder.join("SOUL.md")).unwrap(), initial);
        }
    }
    env.call(Method::DELETE, &format!("{path}?confirm=true"), None, 204)
        .await;
    assert!(!folder.exists());
    env.call(Method::GET, &note, None, 404).await;
    env.call(
        Method::GET,
        &format!("/memory/{}", shared["id"].as_str().unwrap()),
        None,
        200,
    )
    .await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let rows: Vec<i64> =
                sqlx::query_scalar("SELECT note_id FROM memory_vec WHERE note_id IN (?, ?)")
                    .bind(private_row)
                    .bind(shared_row)
                    .fetch_all(&mut *db)
                    .await
                    .unwrap();
            assert_eq!(rows, vec![shared_row]);
            assert_eq!(
                store::get(&mut db, "run", &run).await.unwrap().0["agent_id"],
                id
            );
        })
        .await;
}

#[tokio::test]
async fn g11_effort_must_be_advertised_and_persists_on_a_fresh_peer() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai":[[{"text":"ok"}]]}));
    let id = env.new_skill_agent(&[]).await;
    let path = format!("/agents/{id}/chat/model");
    unsafe {
        std::env::set_var(
            "LEGOS_FAKE_MODELS_FAKEENGINE",
            r#"[{"id":"small","name":"Small"}]"#,
        );
    }
    let (status, reply, _) = env
        .call_raw(
            Method::POST,
            &path,
            Some(json!({"model_id":"small","effort_id":"high"})),
            &[],
        )
        .await;
    env.daemon.peers.clear();
    let (_, fresh, _) = env.call_raw(Method::GET, &path, None, &[]).await;
    let (invalid, _, _) = env
        .call_raw(
            Method::POST,
            &path,
            Some(json!({"model_id":"small","effort_id":"missing"})),
            &[],
        )
        .await;
    unsafe {
        std::env::remove_var("LEGOS_FAKE_MODELS_FAKEENGINE");
    }
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["current_effort_id"], "high");
    assert_eq!(fresh["current_effort_id"], "high", "{fresh}");
    assert_eq!(invalid, 400);
}

#[tokio::test]
async fn g11_initial_access_is_effective_and_invalid_choice_creates_nothing() {
    let env = server().await;
    let mut input =
        json!({"name":"Rhea","engine_id":"eng_fake","role":"Finance","access_level":"none"});
    env.call(Method::POST, "/agents", Some(input.clone()), 400)
        .await;
    assert_eq!(
        env.call(Method::GET, "/agents", None, 200).await["items"],
        json!([])
    );
    input["access_level"] = json!("plan");
    let agent = env.call(Method::POST, "/agents", Some(input), 201).await;
    let path = format!("/agents/{}/chat/access", agent["id"].as_str().unwrap());
    let access = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(access["level"], "plan");
    assert_eq!(access["source"], "chat");
}

#[tokio::test]
async fn g11_soul_template_follows_role_and_requires_auth() {
    let env = server().await;
    let agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name":"Iris","role":"reviewer","engine_id":"eng_fake"})),
            201,
        )
        .await;
    let path = format!("/agents/{}/soul-template", store::field(&agent, "id"));
    let template = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(template["role"], "reviewer");
    assert_eq!(template["text"], crate::identity::default_soul("reviewer"));
    assert!(template["text"].as_str().unwrap().starts_with("# Reviewer"));
    env.call(Method::GET, "/agents/agt_missing/soul-template", None, 404)
        .await;
    let anonymous = env
        .client
        .get(format!("{}{path}", env.base))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status().as_u16(), 401);
}

#[tokio::test]
async fn g11_role_change_reaches_the_next_turn_prompt() {
    let env = server().await;
    let (_space_id, kai_id, _tess_id, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "first"}], [{"text": "second"}]]}));
    let log_dir = tempfile::tempdir().unwrap();
    let prompt_log = log_dir.path().join("prompts.log");
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log);
    }
    probe_proposal_engines(&env).await;
    send_session_body(&env, &session_id, "g11-role-1", json!({"text": "hello"})).await;
    wait_for_session_text(&env, &session_id, "first").await;
    wait_for(
        || async { env.daemon.turns.status(&kai_id) == "idle" },
        "kai idle",
    )
    .await;

    let path = format!("/agents/{kai_id}");
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let (status, _, _) = env
        .call_raw(
            Method::PATCH,
            &path,
            Some(json!({"role":"reviewer"})),
            &[("if-match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);
    send_session_body(&env, &session_id, "g11-role-2", json!({"text": "again"})).await;
    wait_for_session_text(&env, &session_id, "second").await;

    let log = fs::read_to_string(&prompt_log).unwrap();
    assert!(log.contains("Agent: Kai (lead)"), "{log}");
    assert!(log.contains("Agent: Kai (reviewer)"), "{log}");
}
