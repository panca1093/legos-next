use super::*;

fn unique(prefix: &str) -> String {
    let id = store::id("n");
    format!("{prefix} {}", &id[id.len() - 8..])
}

async fn setup(env: &Env, name: &str) -> (String, String) {
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": name})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let agent = env
        .call(
            Method::POST,
            "/engines/eng_fake/agent",
            Some(json!({"space_id": space_id})),
            200,
        )
        .await;
    (space_id, agent["id"].as_str().unwrap().to_owned())
}

async fn agent(env: &Env, extra: Value) -> Value {
    let mut body = json!({"name": unique("Helper"), "role": "Reviewer", "engine_id": "eng_other"});
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    env.call(Method::POST, "/agents", Some(body), 201).await
}

fn offer_body(kind: &str, chat: &str, target: Value) -> Value {
    let mut body = json!({"chat_kind": kind, "chat_id": chat, "title": "Review the schema",
        "brief": "Review the schema and report back."});
    for (key, value) in target.as_object().unwrap() {
        body[key] = value.clone();
    }
    body
}

async fn offer(env: &Env, kind: &str, chat: &str, target: Value) -> Value {
    env.call(
        Method::POST,
        "/handoffs",
        Some(offer_body(kind, chat, target)),
        201,
    )
    .await
}

async fn items(env: &Env, path: &str) -> Vec<Value> {
    env.call(Method::GET, path, None, 200).await["items"]
        .as_array()
        .unwrap()
        .clone()
}

async fn idle(env: &Env, agent: &str) {
    for _ in 0..200 {
        if env.daemon.turns.status(agent) == "idle" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("agent {agent} stayed busy");
}

/// Accepts, waits for the launched turn, and returns the offer and its session.
async fn accept(env: &Env, offer: &Value) -> (Value, Value) {
    let path = format!("/handoffs/{}/accept", offer["id"].as_str().unwrap());
    // Turns left by earlier tests may still hold the engine's two slots.
    let mut reply = env.call_raw(Method::POST, &path, None, &[]).await;
    for _ in 0..200 {
        if reply.0 != 429 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        reply = env.call_raw(Method::POST, &path, None, &[]).await;
    }
    assert_eq!(reply.0, 202, "{}", reply.1);
    let accepted = reply.1;
    assert_eq!(accepted["state"], "accepted", "{accepted}");
    assert_eq!(accepted["status"], "working", "{accepted}");
    idle(env, accepted["agent"]["id"].as_str().unwrap()).await;
    let session = env
        .call(
            Method::GET,
            &format!("/sessions/{}", accepted["session_id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(session["handoff_id"], offer["id"]);
    assert_eq!(session["lead_agent_id"], accepted["agent"]["id"]);
    assert_eq!(session["title"], offer["title"]);
    (accepted, session)
}

async fn space_agents(env: &Env, space: &str) -> Value {
    env.call(Method::GET, &format!("/spaces/{space}"), None, 200)
        .await["agent_ids"]
        .clone()
}

async fn assert_no_goals(env: &Env, space: &str) {
    assert!(
        items(env, &format!("/spaces/{space}/goals"))
            .await
            .is_empty()
    );
    assert!(
        items(env, &format!("/spaces/{space}/issues"))
            .await
            .is_empty()
    );
}

async fn mcp_offer(env: &Env, agent: &str, args: Value) -> String {
    let _script = set_fake_script(json!({"Fake": [[{"mcp": "handoff", "args": args}]]}));
    env.daemon.invalidate_peers();
    env.call_raw(
        Method::POST,
        &format!("/agents/{agent}/chat/messages"),
        Some(json!({"text": "hand it off"})),
        &[("Idempotency-Key", &store::id("idem"))],
    )
    .await;
    for _ in 0..200 {
        let messages = items(env, &format!("/agents/{agent}/chat/messages")).await;
        if let Some(reply) = messages
            .iter()
            .rev()
            .find(|message| message["author"]["kind"] == "agent" && message["state"] == "completed")
            && env.daemon.turns.status(agent) == "idle"
        {
            return reply.to_string();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no reply");
}

#[tokio::test]
async fn offer_refuses_bad_targets() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Refusals").await;
    let twin = unique("Twin");
    agent(&env, json!({"name": twin})).await;
    agent(&env, json!({"name": twin})).await;
    let archived = agent(&env, json!({})).await;
    env.call(
        Method::POST,
        &format!("/agents/{}/archive", archived["id"].as_str().unwrap()),
        None,
        200,
    )
    .await;
    let deaf = agent(&env, json!({"can_receive": false})).await;
    let follower = agent(&env, json!({"can_lead": false})).await;
    let taken = agent(&env, json!({})).await;
    let before = items(&env, "/agents").await.len();
    let cases = [
        (json!({}), "exactly one"),
        (
            json!({"engine_id": "eng_other", "agent_id": taken["id"]}),
            "exactly one",
        ),
        (json!({"agent_id": fake}), "itself"),
        (json!({"engine_id": "eng_fake"}), "itself"),
        (json!({"agent": "Nobody Here"}), "Unknown agent"),
        (json!({"agent": twin}), "ambiguous"),
        (json!({"agent_id": archived["id"]}), "archived"),
        (json!({"agent_id": deaf["id"]}), "cannot receive"),
        (json!({"agent_id": follower["id"]}), "cannot lead"),
        (json!({"engine": "nope"}), "Unknown engine"),
        (
            json!({"new_agent": {"name": taken["name"].as_str().unwrap().to_uppercase(), "purpose": "p", "engine": "other"}}),
            "already",
        ),
        (
            json!({"new_agent": {"name": unique("Wordy"), "purpose": "p".repeat(81), "engine": "other"}}),
            "purpose",
        ),
    ];
    for (target, reason) in cases {
        let (status, body, _) = env
            .call_raw(
                Method::POST,
                "/handoffs",
                Some(offer_body("agent", &fake, target.clone())),
                &[],
            )
            .await;
        assert!((400..500).contains(&status), "{target}: {status} {body}");
        assert!(body.to_string().contains(reason), "{target}: {body}");
    }
    let homeless = agent(&env, json!({})).await;
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            "/handoffs",
            Some(offer_body(
                "agent",
                homeless["id"].as_str().unwrap(),
                json!({"engine_id": "eng_fake"}),
            )),
            &[],
        )
        .await;
    assert!((400..500).contains(&status), "{status} {body}");
    assert!(body.to_string().contains("space"), "{body}");

    let access = format!("/agents/{fake}/chat/access");
    env.call(Method::POST, &access, Some(json!({"level": "plan"})), 200)
        .await;
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            "/handoffs",
            Some(offer_body("agent", &fake, json!({"engine": "askmode"}))),
            &[],
        )
        .await;
    env.call(Method::POST, &access, Some(json!({"level": null})), 200)
        .await;
    assert!((400..500).contains(&status), "{status} {body}");
    assert!(body.to_string().contains("read-only"), "{body}");

    let reply = mcp_offer(
        &env,
        &fake,
        json!({"engine": "other", "title": "T", "brief": "B", "reason": "R"}),
    )
    .await;
    assert!(reply.contains("summary"), "{reply}");

    assert!(
        items(&env, &format!("/handoffs?chat_id={fake}"))
            .await
            .is_empty()
    );
    assert_eq!(items(&env, "/agents").await.len(), before + 1);
    offer(&env, "agent", &fake, json!({"engine_id": "eng_other"})).await;
    assert_no_goals(&env, &space).await;
}

#[tokio::test]
async fn accept_agent_in_space() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff In Space").await;
    let target = agent(&env, json!({"space_ids": [space]})).await;
    let agents = items(&env, "/agents").await.len();
    let pending = offer(&env, "agent", &fake, json!({"agent": target["name"]})).await;
    assert_eq!(pending["agent"]["placement"], "in_space", "{pending}");
    assert_eq!(pending["agent"]["role"], "Reviewer");
    assert!(pending["session_id"].is_null() && pending["status"].is_null());
    assert!(pending.get("goal_id").is_none() && pending.get("target").is_none());
    let sessions = format!("/spaces/{space}/sessions");
    assert!(items(&env, &sessions).await.is_empty());

    let (accepted, session) = accept(&env, &pending).await;
    assert_eq!(accepted["agent"]["id"], target["id"]);
    assert_eq!(items(&env, &sessions).await.len(), 1);
    assert_eq!(items(&env, "/agents").await.len(), agents);
    let messages = items(
        &env,
        &format!("/sessions/{}/messages", session["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(
        messages[0]["parts"][0]["text"],
        "Review the schema and report back."
    );
    assert_eq!(
        messages[0]["author"],
        json!({"kind": "agent", "agent_id": fake})
    );
    assert!(session["worktree_id"].is_null());
    assert_no_goals(&env, &space).await;
}

#[tokio::test]
async fn joins_outside_agent() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Join").await;
    let target = agent(&env, json!({})).await;
    let members = space_agents(&env, &space).await;
    let pending = offer(&env, "agent", &fake, json!({"agent_id": target["id"]})).await;
    assert_eq!(pending["agent"]["placement"], "join", "{pending}");
    assert_eq!(space_agents(&env, &space).await, members);

    accept(&env, &pending).await;
    let members = space_agents(&env, &space).await;
    assert!(
        members.as_array().unwrap().contains(&target["id"]),
        "{members}"
    );
}

#[tokio::test]
async fn creates_new_agent() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff New").await;
    let name = unique("Dora");
    let agents = items(&env, "/agents").await.len();
    let pending = offer(
        &env,
        "agent",
        &fake,
        json!({"new_agent": {"name": name, "purpose": "Database reviews", "engine": "other"}, "reason": "Knows SQL"}),
    )
    .await;
    assert_eq!(pending["agent"]["placement"], "new", "{pending}");
    assert!(pending["agent"]["id"].is_null());
    assert_eq!(items(&env, "/agents").await.len(), agents);

    let (accepted, _) = accept(&env, &pending).await;
    assert_eq!(items(&env, "/agents").await.len(), agents + 1);
    let id = accepted["agent"]["id"].as_str().unwrap();
    let created = env
        .call(Method::GET, &format!("/agents/{id}"), None, 200)
        .await;
    assert_eq!(created["name"], name);
    assert_eq!(created["title"], "Database reviews");
    assert!(
        space_agents(&env, &space)
            .await
            .as_array()
            .unwrap()
            .contains(&created["id"])
    );
    assert_no_goals(&env, &space).await;
}

#[tokio::test]
async fn accept_engine_target_offered_through_mcp() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Engine").await;
    let reply = mcp_offer(
        &env,
        &fake,
        json!({"engine": "other", "title": "Implement helper", "brief": "Write helper.",
            "summary": "A helper is needed.", "reason": "Other is free."}),
    )
    .await;
    assert!(reply.contains("handoff_id"), "{reply}");
    let offers = items(&env, &format!("/handoffs?chat_id={fake}")).await;
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0]["agent"]["engine_id"], "eng_other");
    assert_eq!(offers[0]["summary"], "A helper is needed.");
    let card = items(&env, &format!("/agents/{fake}/chat/messages")).await;
    assert!(card.iter().any(|message| {
        message["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|part| part["card"] == "handoff" && part["ref"] == offers[0]["id"])
    }));

    let (accepted, _) = accept(&env, &offers[0]).await;
    let id = accepted["agent"]["id"].as_str().unwrap();
    let target = env
        .call(Method::GET, &format!("/agents/{id}"), None, 200)
        .await;
    assert_eq!(target["implicit_engine"], "eng_other");
    assert_no_goals(&env, &space).await;
}

#[tokio::test]
async fn decline_changes_only_the_offer() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Decline").await;
    let agents = items(&env, "/agents").await.len();
    let pending = offer(
        &env,
        "agent",
        &fake,
        json!({"new_agent": {"name": unique("Nope"), "purpose": "p", "engine": "other"}}),
    )
    .await;
    let path = format!("/handoffs/{}", pending["id"].as_str().unwrap());
    let declined = env
        .call(Method::POST, &format!("{path}/decline"), None, 200)
        .await;
    assert_eq!(declined["state"], "declined");
    for action in ["accept", "decline"] {
        env.call(Method::POST, &format!("{path}/{action}"), None, 409)
            .await;
    }
    assert_eq!(items(&env, "/agents").await.len(), agents);
    assert!(
        items(&env, &format!("/spaces/{space}/sessions"))
            .await
            .is_empty()
    );
    assert_no_goals(&env, &space).await;
}

fn git_in(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

async fn add_repo(env: &Env, space: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("repo dir");
    git_in(dir.path(), &["init", "-b", "main"]);
    git_in(dir.path(), &["config", "user.name", "Test"]);
    git_in(dir.path(), &["config", "user.email", "test@example.com"]);
    git_in(dir.path(), &["commit", "--allow-empty", "-m", "init"]);
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space}/sources"),
            Some(json!({"kind": "repo", "name": unique("app"), "path": dir.path()})),
            201,
        )
        .await;
    (dir, source["id"].as_str().unwrap().to_owned())
}

async fn repo_session(env: &Env, space: &str, lead: &str, source: &str) -> Value {
    env.call(
        Method::POST,
        &format!("/spaces/{space}/sessions"),
        Some(json!({"mode": "branch", "source_id": source, "lead_agent_id": lead})),
        201,
    )
    .await
}

fn refs_and_trees(dir: &std::path::Path) -> (String, String) {
    (
        git_in(dir, &["branch", "--list"]),
        git_in(dir, &["worktree", "list"]),
    )
}

#[tokio::test]
async fn double_accept_starts_one_session() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Twice").await;
    let (repo, source) = add_repo(&env, &space).await;
    let origin = repo_session(&env, &space, &fake, &source).await;
    let pending = offer(
        &env,
        "session",
        origin["id"].as_str().unwrap(),
        json!({"engine_id": "eng_other"}),
    )
    .await;
    let path = format!("/handoffs/{}/accept", pending["id"].as_str().unwrap());
    let (first, second) = tokio::join!(
        env.call_raw(Method::POST, &path, None, &[]),
        env.call_raw(Method::POST, &path, None, &[])
    );
    let mut codes = [first.0, second.0];
    codes.sort_unstable();
    assert_eq!(codes, [202, 409], "{} {}", first.1, second.1);
    let winner = if first.0 == 202 { first.1 } else { second.1 };
    idle(&env, winner["agent"]["id"].as_str().unwrap()).await;
    assert_eq!(
        items(&env, &format!("/spaces/{space}/sessions"))
            .await
            .len(),
        2
    );
    let (_, trees) = refs_and_trees(repo.path());
    assert_eq!(trees.lines().count(), 3, "{trees}");
}

#[tokio::test]
async fn failed_accept_rolls_back() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Rollback").await;
    let (repo, source) = add_repo(&env, &space).await;
    let origin = repo_session(&env, &space, &fake, &source).await;
    let name = unique("Ghost");
    let pending = offer(
        &env,
        "session",
        origin["id"].as_str().unwrap(),
        json!({"new_agent": {"name": name, "purpose": "p", "engine": "other"}}),
    )
    .await;
    let before = refs_and_trees(repo.path());
    let members = space_agents(&env, &space).await;
    let slots: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|id| {
            let chat = crate::chat::Chat {
                kind: crate::chat::Kind::Session,
                data: json!({"id": format!("ses_slot_{id}")}),
            };
            env.daemon
                .turns
                .reserve(
                    &chat,
                    &json!({"id": id}),
                    env.daemon.engine("eng_other").unwrap(),
                )
                .unwrap()
        })
        .collect();
    let id = pending["id"].as_str().unwrap();
    env.call(Method::POST, &format!("/handoffs/{id}/accept"), None, 429)
        .await;
    drop(slots);
    let after = env
        .call(Method::GET, &format!("/handoffs/{id}"), None, 200)
        .await;
    assert_eq!(after["state"], "pending");
    assert!(after["session_id"].is_null());
    assert_eq!(refs_and_trees(repo.path()), before);
    assert_eq!(
        items(&env, &format!("/spaces/{space}/sessions"))
            .await
            .len(),
        1
    );
    assert_eq!(space_agents(&env, &space).await, members);
    assert!(
        !items(&env, "/agents")
            .await
            .iter()
            .any(|agent| agent["name"] == name)
    );
    accept(&env, &pending).await;
}

#[tokio::test]
async fn accept_takes_access_and_repo() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Access").await;
    let (_repo, source) = add_repo(&env, &space).await;
    let origin = repo_session(&env, &space, &fake, &source).await;
    let origin_id = origin["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/sessions/{origin_id}/access"),
        Some(json!({"level": "plan"})),
        200,
    )
    .await;
    let pending = offer(
        &env,
        "session",
        origin_id,
        json!({"engine_id": "eng_other"}),
    )
    .await;
    let (_, session) = accept(&env, &pending).await;
    let id = session["id"].as_str().unwrap();
    let access = env
        .call(Method::GET, &format!("/sessions/{id}/access"), None, 200)
        .await;
    assert_eq!(access["level"], "plan");
    assert_eq!(access["source"], "chat");
    assert_eq!(session["source_id"], source);
    assert_ne!(session["worktree_id"], origin["worktree_id"]);
    let worktree = session["worktree_id"].as_str().unwrap();
    let tree = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::get(&mut db, "worktree", worktree).await.unwrap().0
        })
        .await;
    assert_eq!(tree["branch"], format!("legos/{id}"));

    // One repo: an agent chat uses it; two: it cannot choose.
    let pending = offer(&env, "agent", &fake, json!({"engine_id": "eng_other"})).await;
    let (_, session) = accept(&env, &pending).await;
    assert_eq!(session["source_id"], source);
    let (_second, _) = add_repo(&env, &space).await;
    let pending = offer(&env, "agent", &fake, json!({"engine_id": "eng_other"})).await;
    let (_, session) = accept(&env, &pending).await;
    assert!(session["worktree_id"].is_null(), "{session}");
}

#[tokio::test]
async fn legacy_row_lists_accepts_declines() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Legacy").await;
    let chat = env
        .call(Method::GET, &format!("/agents/{fake}/chat"), None, 200)
        .await;
    let chat_id = chat["id"].as_str().unwrap().to_owned();
    let row = |state: &str| {
        json!({"id": store::id("hof"), "chat_id": chat_id, "chat_kind": "agent",
            "chat_external_id": fake, "space_id": space, "from_agent_id": fake,
            "from_engine_id": "eng_fake", "engine_id": "eng_other", "engine_name": "Other",
            "model_id": null, "title": "Old offer", "brief": "Do the old thing.", "state": state,
            "goal_id": null, "issue_id": null, "issue_status": null, "summary": null,
            "reason": null, "created_at": store::now(), "resolved_at": null})
    };
    let (first, second) = (row("pending"), row("pending"));
    let mut done = row("accepted");
    done["issue_status"] = json!("done");
    done["summary"] = json!("Old result");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for row in [&first, &second, &done] {
                store::add(&mut db, "handoff", &chat_id, row).await.unwrap();
            }
        })
        .await;
    let listed = items(&env, &format!("/handoffs?chat_id={fake}")).await;
    assert_eq!(listed.len(), 3);
    for item in &listed {
        assert_eq!(item["agent"]["engine_id"], "eng_other", "{item}");
        assert_eq!(item["agent"]["name"], "Other");
        assert!(item.get("goal_id").is_none() && item.get("issue_status").is_none());
    }
    let old = listed.iter().find(|item| item["id"] == done["id"]).unwrap();
    assert_eq!(old["result"], "Old result");
    assert_eq!(old["status"], "done");
    assert!(old["summary"].is_null());

    accept(&env, &first).await;
    let declined = env
        .call(
            Method::POST,
            &format!("/handoffs/{}/decline", second["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(declined["state"], "declined");
    assert_eq!(declined["agent"]["name"], "Other");
}

#[tokio::test]
async fn a_handoff_does_not_swap_a_model_the_engine_lacks() {
    let env = server().await;
    let (_, fake) = setup(&env, "Handoff Model").await;
    // A turn that did run would say so, only a refused model can keep it out.
    let _script = set_fake_script(json!({"Other": [[{"text": "ran anyway"}]]}));
    env.daemon.invalidate_peers();
    let pending = offer(
        &env,
        "agent",
        &fake,
        json!({"engine_id": "eng_other", "model_id": "invented-model"}),
    )
    .await;
    let (_, session) = accept(&env, &pending).await;
    let id = session["id"].as_str().unwrap();
    let messages = items(&env, &format!("/sessions/{id}/messages")).await;
    assert!(
        messages.iter().any(|message| message["state"] == "failed"),
        "{messages:?}"
    );
    assert!(!json!(messages).to_string().contains("ran anyway"));
    env.call(Method::GET, &format!("/sessions/{id}/model"), None, 200)
        .await;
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
