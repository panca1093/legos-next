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

async fn start(env: &Env, offer: &Value) -> Value {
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
    accepted
}

/// Accepts, waits for the launched turn, and returns the offer and its session.
async fn accept(env: &Env, offer: &Value) -> (Value, Value) {
    let accepted = start(env, offer).await;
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
async fn a_waiting_offer_goes_to_another_agent_and_a_taken_one_stays() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Assign").await;
    let first = agent(&env, json!({"space_ids": [space]})).await;
    let second = agent(&env, json!({"space_ids": [space], "engine_id": "eng_fake"})).await;
    let target = json!({"agent_id": first["id"], "model_id": "m1"});
    let pending = offer(&env, "agent", &fake, target).await;
    let path = format!("/handoffs/{}", pending["id"].as_str().unwrap());
    let give = |id: &Value| Some(json!({"agent_id": id}));

    env.call(Method::PATCH, &path, give(&json!(fake)), 400)
        .await;
    env.call(Method::PATCH, &path, Some(json!({"title":" "})), 400)
        .await;
    assert_eq!(handoff(&env, &pending).await["agent"]["id"], first["id"]);
    let given = env
        .call(Method::PATCH, &path, give(&second["id"]), 200)
        .await;
    assert_eq!(
        (
            &given["agent"]["id"],
            &given["engine_id"],
            &given["model_id"]
        ),
        (&second["id"], &json!("eng_fake"), &Value::Null)
    );

    let (_repo, source) = add_repo(&env, &space).await;
    let more = json!({"title":"Read it","brief":"Read all of it.","source_id":source});
    let changed = env.call(Method::PATCH, &path, Some(more), 200).await;
    assert_eq!(
        (
            &changed["title"],
            &changed["brief"],
            &changed["source_id"],
            &changed["agent"]["id"]
        ),
        (
            &json!("Read it"),
            &json!("Read all of it."),
            &json!(source),
            &second["id"]
        )
    );
    env.call(Method::PATCH, &path, Some(json!({"source_id": 123})), 400)
        .await;
    assert_eq!(handoff(&env, &pending).await["source_id"], json!(source));
    env.call(
        Method::PATCH,
        &path,
        Some(json!({"source_id":"src_none"})),
        404,
    )
    .await;
    let bare = Some(json!({"source_id":null,"title":"Review the schema",
        "brief":"Review the schema and report back."}));
    env.call(Method::PATCH, &path, bare, 200).await;

    let (accepted, session) = accept(&env, &pending).await;
    assert_eq!(accepted["agent"]["id"], second["id"]);
    assert_eq!(session["worktree_id"], Value::Null);
    assert_eq!(session["lead_agent_id"], second["id"]);
    env.call(Method::PATCH, &path, give(&first["id"]), 409)
        .await;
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
async fn changing_a_pending_offer_during_accept_discards_the_old_worktree() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Edit Race").await;
    let (repo, first) = add_repo(&env, &space).await;
    let pending = offer(&env, "agent", &fake, json!({"engine_id": "eng_other"})).await;
    assert_eq!(pending["source_id"], first);
    let (_other, second) = add_repo(&env, &space).await;
    let path = format!("/handoffs/{}", pending["id"].as_str().unwrap());
    let take = format!("{path}/accept");
    let before = refs_and_trees(repo.path());

    // Hold the commit until Git has started the checkout and the owner has changed the offer.
    let held = env.daemon.terminal_paths.lock().await;
    let (reply, ()) = tokio::join!(env.call_raw(Method::POST, &take, None, &[]), async {
        wait_for(
            || async { repo.path().join(".git/worktrees").exists() },
            "checkout of the first repository",
        )
        .await;
        env.call(Method::PATCH, &path, Some(json!({"source_id":second})), 200)
            .await;
        drop(held);
    });
    assert_eq!(reply.0, 409, "{}", reply.1);
    assert_eq!(refs_and_trees(repo.path()), before);
    let changed = handoff(&env, &pending).await;
    assert_eq!(changed["state"], "pending");
    assert!(changed["session_id"].is_null());
    let (_, session) = accept(&env, &changed).await;
    assert_eq!(session["source_id"], second);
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

#[cfg(unix)]
#[tokio::test]
async fn concurrent_branch_sessions_add_worktrees_one_at_a_time() {
    use std::os::unix::fs::PermissionsExt;
    let env = server().await;
    let (space, fake) = setup(&env, "Worktree Race").await;
    let (repo, source) = add_repo(&env, &space).await;
    let linked = tempfile::tempdir().expect("linked checkout");
    let linked_path = linked.path().to_str().unwrap();
    git_in(repo.path(), &["worktree", "add", "-b", "side", linked_path]);
    let side = env
        .call(
            Method::POST,
            &format!("/spaces/{space}/sources"),
            Some(json!({"kind": "repo", "name": unique("side"), "path": linked_path})),
            201,
        )
        .await;
    let side = side["id"].as_str().unwrap();
    // Git's own collision is rare, so this hook makes `worktree add` fail whenever two overlap.
    let hook = repo.path().join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let busy = repo.path().join("busy");
    let script = format!(
        "#!/bin/sh\nmkdir '{0}' || exit 1\nsleep 0.1\nrmdir '{0}'\n",
        busy.display()
    );
    std::fs::write(&hook, script).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    tokio::join!(
        repo_session(&env, &space, &fake, &source),
        repo_session(&env, &space, &fake, &source),
        repo_session(&env, &space, &fake, &source),
        repo_session(&env, &space, &fake, side),
        repo_session(&env, &space, &fake, side),
        repo_session(&env, &space, &fake, side)
    );
    let (_, trees) = refs_and_trees(repo.path());
    assert_eq!(trees.lines().count(), 8, "{trees}");
}

#[tokio::test]
async fn branch_list_waits_only_for_a_half_written_worktree() {
    use crate::http::workspace::{checked_out_branches, common_dir, lock_worktrees};
    let env = server().await;
    let (space, _) = setup(&env, "Worktree List").await;
    let (repo, _) = add_repo(&env, &space).await;
    let common = common_dir(repo.path()).await.expect("git dir");
    let adding = lock_worktrees(common.clone()).await;
    let free =
        tokio::time::timeout(Duration::from_secs(10), checked_out_branches(repo.path())).await;
    assert!(free.expect("no wait for a checkout").is_ok());

    let half = common.join("worktrees/half");
    std::fs::create_dir_all(&half).unwrap();
    for (name, text) in [
        ("HEAD", "ref: refs/heads/half\n"),
        ("gitdir", "/nowhere/.git\n"),
        ("commondir", ""),
    ] {
        std::fs::write(half.join(name), text).unwrap();
    }
    let mut waiting = Box::pin(checked_out_branches(repo.path()));
    let early = tokio::time::timeout(Duration::from_millis(500), &mut waiting).await;
    assert!(early.is_err(), "a half-written entry is read again later");
    std::fs::write(half.join("commondir"), "../..\n").unwrap();
    drop(adding);
    assert!(waiting.await.is_ok());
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
    assert_eq!(tree["branch"], "", "Studio makes no branch of its own");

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
    let agent = json!({"id": session["lead_agent_id"]});
    assert_eq!(handoff(&env, &pending).await["status"], "failed");
    unsafe {
        std::env::set_var(
            "LEGOS_FAKE_MODELS_FAKEENGINE",
            r#"[{"id":"small","name":"Small"}]"#,
        );
    }
    env.daemon.invalidate_peers();
    env.call(
        Method::POST,
        &format!("/sessions/{id}/model"),
        Some(json!({"model_id": "small"})),
        200,
    )
    .await;
    say(&env, &session, &agent, "use this one").await;
    unsafe { std::env::remove_var("LEGOS_FAKE_MODELS_FAKEENGINE") };
    env.daemon.invalidate_peers();
    let done = handoff(&env, &pending).await;
    assert_eq!(done["status"], "done", "{done}");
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

/// Offers a handoff from the fake agent's chat to a new space member whose turns follow `turns`.
async fn scripted(env: &Env, space_name: &str, turns: Value) -> (tempfile::TempDir, Value, Value) {
    let (space, fake) = setup(env, space_name).await;
    let target = agent(env, json!({"space_ids": [space]})).await;
    let script = set_fake_script(json!({
        target["name"].as_str().unwrap(): turns,
        "Fake/home if Task report for the owner":[[{"text":"I reviewed the result"}]],
    }));
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", script.path().join("prompts")) };
    env.daemon.invalidate_peers();
    let pending = offer(env, "agent", &fake, json!({"agent_id": target["id"]})).await;
    (script, pending, target)
}

async fn handoff(env: &Env, offer: &Value) -> Value {
    let path = format!("/handoffs/{}", offer["id"].as_str().unwrap());
    env.call(Method::GET, &path, None, 200).await
}

async fn say(env: &Env, session: &Value, agent: &Value, text: &str) {
    let path = format!("/sessions/{}/messages", session["id"].as_str().unwrap());
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &path,
            Some(json!({"text": text})),
            &[("Idempotency-Key", &store::id("idem"))],
        )
        .await;
    assert!((200..300).contains(&status), "{status} {body}");
    idle(env, agent["id"].as_str().unwrap()).await;
}

async fn reports(env: &Env, offer: &Value) -> Vec<String> {
    let path = format!(
        "/agents/{}/chat/messages?limit=200&latest=true",
        store::field(offer, "from_agent_id")
    );
    let messages = items(env, &path).await;
    assert!(!messages.iter().any(|m| m["author"]["kind"] == "system"
        && store::field(&m["parts"][0], "text").contains("finished “")));
    messages
        .iter()
        .filter(|message| message["author"]["kind"] == "agent" && message["state"] == "completed")
        .filter_map(|message| message["parts"][0]["text"].as_str())
        .map(str::to_owned)
        .collect()
}

async fn reported(env: &Env, offer: &Value, count: usize) {
    wait_for(
        async || reports(env, offer).await.len() >= count,
        "handoff report",
    )
    .await;
    assert_eq!(
        reports(env, offer).await,
        vec!["I reviewed the result"; count]
    );
}

fn report_prompt(script: &tempfile::TempDir) -> String {
    fs::read_to_string(script.path().join("prompts"))
        .unwrap()
        .lines()
        .find_map(|line| {
            let call: Value = serde_json::from_str(line).ok()?;
            let task = call["prompt"][0]["text"]
                .as_str()?
                .rsplit("\nTask\n")
                .next()?;
            task.starts_with("Task report for the owner")
                .then(|| task.to_owned())
        })
        .unwrap()
}

#[tokio::test]
async fn handoff_done_reports_once() {
    let env = server().await;
    let turns = json!([[{"text": "Looking first."}, {"tool": {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "ls", "status": "completed"}}, {"text": "scripted reply"}], [{"text": "second reply"}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Done", turns).await;
    let (_, session) = accept(&env, &pending).await;
    let done = handoff(&env, &pending).await;
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["result"], "scripted reply");
    // The user approved the brief, so the target is not sent to propose a goal for it.
    let (id, lead) = (
        session["id"].as_str().unwrap(),
        target["id"].as_str().unwrap(),
    );
    let kind = crate::chat::Kind::Session;
    let (prompt, _) = lead_prompt(&env, kind, id, lead, false, None).await;
    assert!(!prompt.contains("goal_propose"), "{prompt}");
    let scope = home::scope_for(&env, kind, id, lead).await;
    let listed = home::mcp_call(&env, scope.clone(), "tools/list", json!({})).await;
    let names = home::tool_names(&listed);
    assert!(names.contains(&"handoff".to_owned()) && !names.contains(&"goal_propose".to_owned()));
    let call = json!({"name": "goal_propose", "arguments": {"title": "Sneaky",
        "issues": [{"key": "a", "agent": lead, "kind": "read", "title": "Look"}]}});
    let refused = home::mcp_call(&env, scope, "tools/call", call).await;
    assert_eq!(refused["isError"], true, "{refused}");
    reported(&env, &pending, 1).await;
    let task = report_prompt(&_script);
    assert!(
        task.contains("Review the schema") && task.contains("scripted reply"),
        "{task}"
    );

    say(&env, &session, &target, "once more").await;
    assert_eq!(handoff(&env, &pending).await["result"], "scripted reply");
    assert_eq!(reports(&env, &pending).await.len(), 1);
}

#[tokio::test]
async fn a_reply_without_text_is_done_without_a_result() {
    let env = server().await;
    let turns = json!([[{"stop": "end_turn"}]]);
    let (_script, pending, _target) = scripted(&env, "Handoff Silent", turns).await;
    accept(&env, &pending).await;
    let done = handoff(&env, &pending).await;
    assert_eq!(done["status"], "done", "{done}");
    assert!(done["result"].is_null());
    reported(&env, &pending, 1).await;
    assert!(report_prompt(&_script).contains("Review the schema"));
}

#[tokio::test]
async fn stopping_the_turn_fails_the_handoff() {
    let env = server().await;
    let turns = json!([[{"text": "Working"}, {"sleep_ms": 20000}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Stop", turns).await;
    let accepted = start(&env, &pending).await;
    let path = format!(
        "/sessions/{}/stop",
        accepted["session_id"].as_str().unwrap()
    );
    let (status, body, _) = env.call_raw(Method::POST, &path, None, &[]).await;
    assert!((200..300).contains(&status), "{status} {body}");
    idle(&env, target["id"].as_str().unwrap()).await;
    let stopped = handoff(&env, &pending).await;
    assert_eq!(stopped["status"], "failed", "{stopped}");
    assert!(reports(&env, &pending).await.is_empty());
}

#[tokio::test]
async fn accept_checks_the_target_again() {
    let env = server().await;
    let (_script, pending, target) = scripted(&env, "Handoff Recheck", json!([])).await;
    let path = format!("/agents/{}", target["id"].as_str().unwrap());
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let (status, body, _) = env
        .call_raw(
            Method::PATCH,
            &path,
            Some(json!({"can_receive": false})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let path = format!("/handoffs/{}/accept", pending["id"].as_str().unwrap());
    let (status, body, _) = env.call_raw(Method::POST, &path, None, &[]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.to_string().contains("cannot receive work"), "{body}");
    let after = handoff(&env, &pending).await;
    assert_eq!(after["state"], "pending", "{after}");
    assert!(after["session_id"].is_null());
}

#[tokio::test]
async fn a_handoff_drops_its_report_after_the_space_is_archived() {
    let env = server().await;
    let turns = json!([[{"sleep_ms": 1500}, {"text": "done late"}]]);
    let (space, _) = setup(&env, "Handoff Archive").await;
    let lead = agent(&env, json!({"space_ids": [space]})).await;
    let target = agent(&env, json!({"space_ids": [space]})).await;
    let _script = set_fake_script(json!({target["name"].as_str().unwrap(): turns}));
    env.daemon.invalidate_peers();
    let body = json!({"mode": "none", "title": "Origin", "lead_agent_id": lead["id"]});
    let path = format!("/spaces/{space}/sessions");
    let origin = env.call(Method::POST, &path, Some(body), 201).await;
    let origin = origin["id"].as_str().unwrap();
    let pending = offer(&env, "session", origin, json!({"agent_id": target["id"]})).await;
    start(&env, &pending).await;
    // Past the start of the turn, which needs the space.
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let archive = format!("/spaces/{space}");
    let (status, body, _) = env.call_raw(Method::DELETE, &archive, None, &[]).await;
    assert!((200..300).contains(&status), "{status} {body}");
    idle(&env, target["id"].as_str().unwrap()).await;

    let mut db = env
        .app
        .scope(async || store::connection().await.unwrap())
        .await;
    let found: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages WHERE chat_id = ? AND data NOT LIKE '%\"card\":\"handoff\"%' AND (data LIKE '%finished%' OR json_extract(data,'$.author.kind')='agent')",
    )
    .bind(origin)
    .fetch_one(&mut *db)
    .await
    .unwrap();
    assert_eq!(found, 0);
}

#[tokio::test]
async fn failed_then_done() {
    let env = server().await;
    let turns = json!([[{"stop": "refusal"}], [{"text": "recovered"}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Retry", turns).await;
    let (_, session) = accept(&env, &pending).await;
    let failed = handoff(&env, &pending).await;
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(failed["error"], "refusal");
    reported(&env, &pending, 1).await;
    let task = report_prompt(&_script);
    assert!(
        task.contains("refusal") && task.contains("Offer the corrected handoff"),
        "{task}"
    );

    say(&env, &session, &target, "try again").await;
    let done = handoff(&env, &pending).await;
    assert_eq!(done["status"], "done", "{done}");
    assert!(done["error"].is_null());
    reported(&env, &pending, 2).await;
}

#[tokio::test]
async fn failed_handoff_reoffered_and_failing_again_reports_each_time() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Fail Twice").await;
    let target = agent(&env, json!({"space_ids": [space]})).await;
    let script = set_fake_script(json!({
        target["name"].as_str().unwrap(): [[{"stop": "refusal"}], [{"stop": "refusal"}]],
        "Fake/home if Review the schema": [
            [{"mcp": "handoff", "args": {"agent_id": target["id"], "title": "Retry schema", "summary": "Retry with fix", "reason": "Earlier run failed", "brief": "Try again cleanly."}}, {"text": "First failure explained"}]
        ],
        "Fake/home if Retry schema": [
            [{"text": "Second failure explained"}]
        ]
    }));
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", script.path().join("prompts")) };
    env.daemon.invalidate_peers();
    let first = offer(&env, "agent", &fake, json!({"agent_id": target["id"]})).await;
    accept(&env, &first).await;
    let failed = handoff(&env, &first).await;
    assert_eq!(failed["status"], "failed", "{failed}");
    wait_for(
        async || {
            reports(&env, &first)
                .await
                .iter()
                .any(|t| t.contains("First failure explained"))
        },
        "first failure report",
    )
    .await;
    // The new offer created by the lead waits as pending (nothing runs before the owner starts it).
    let list = items(
        &env,
        &format!("/handoffs?chat_id={}", store::field(&first, "chat_id")),
    )
    .await;
    let second = list
        .iter()
        .find(|h| h["id"] != first["id"])
        .expect("lead offered corrected handoff")
        .clone();
    assert_eq!(second["state"], "pending");
    accept(&env, &second).await;
    let failed_again = handoff(&env, &second).await;
    assert_eq!(failed_again["status"], "failed", "{failed_again}");
    wait_for(
        async || {
            reports(&env, &first)
                .await
                .iter()
                .any(|t| t.contains("Second failure explained"))
        },
        "second failure report",
    )
    .await;
}

#[tokio::test]
async fn question_keeps_working_until_answered() {
    let env = server().await;
    let turns = json!([[{"mcp": "ask_user", "args": {"question": "Which schema?"}}], [{"text": "the new one"}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Question", turns).await;
    let (_, session) = accept(&env, &pending).await;
    let waiting = handoff(&env, &pending).await;
    assert_eq!(waiting["status"], "working", "{waiting}");
    assert!(reports(&env, &pending).await.is_empty());

    say(&env, &session, &target, "new").await;
    let done = handoff(&env, &pending).await;
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["result"], "the new one");
}

#[tokio::test]
async fn a_queued_message_that_cannot_start_fails_the_handoff() {
    let env = server().await;
    let turns = json!([[{"sleep_ms": 1500}, {"cost": 0.75}, {"mcp": "ask_user", "args": {"question": "Which schema?"}}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Queue", turns).await;
    let accepted = start(&env, &pending).await;
    let session = accepted["session_id"].as_str().unwrap();
    let body = json!({"text": "also this", "delivery": "queue"});
    let queued = send_session_body(&env, session, &store::id("idem"), body).await;
    assert_eq!(queued["queued"], true, "{queued}");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let id = target["id"].as_str().unwrap();
            let (mut agent, _) = store::get(&mut db, "agent", id).await.unwrap();
            // The running turn may spend exactly this much; after that nothing new starts.
            agent["budget_monthly_usd"] = json!(0.75);
            store::save(&mut db, &agent).await.unwrap();
        })
        .await;
    // The agent is free before its queue is handled, so wait for the card itself.
    wait_for(
        || async { handoff(&env, &pending).await["status"] != "working" },
        "handoff settled",
    )
    .await;
    let failed = handoff(&env, &pending).await;
    assert_eq!(failed["status"], "failed", "{failed}");
    let messages = items(&env, &format!("/sessions/{session}/messages")).await;
    let refused = messages
        .iter()
        .find(|message| message["parts"][0]["text"] == "also this")
        .unwrap();
    assert_eq!(refused["state"], "failed", "{refused}");
    assert_eq!(failed["error"], refused["error"]);
}

#[tokio::test]
async fn a_turn_that_breaks_before_it_is_recorded_fails_the_handoff() {
    let env = server().await;
    let turns = json!([[{"mcp": "ask_user", "args": {"question": "Which schema?"}}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Broken", turns).await;
    let (_, session) = accept(&env, &pending).await;
    assert_eq!(handoff(&env, &pending).await["status"], "working");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let id = session["id"].as_str().unwrap();
            let runs = store::list(&mut db, "run", Some(id)).await.unwrap();
            let (mut row, _) = store::get(&mut db, "session", id).await.unwrap();
            // Reusing a run id makes the next turn break on its first write.
            row["run_id"] = runs[0]["id"].clone();
            store::save(&mut db, &row).await.unwrap();
        })
        .await;
    say(&env, &session, &target, "the new one").await;
    let failed = handoff(&env, &pending).await;
    assert_eq!(failed["status"], "failed", "{failed}");
    assert!(failed["error"].is_string(), "{failed}");
}

#[tokio::test]
async fn a_fork_does_not_settle_the_handoff() {
    let env = server().await;
    let turns = json!([[{"mcp": "ask_user", "args": {"question": "Which schema?"}}]]);
    let (_script, pending, target) = scripted(&env, "Handoff Fork", turns).await;
    let (_, session) = accept(&env, &pending).await;
    let path = format!("/sessions/{}", session["id"].as_str().unwrap());
    let messages = items(&env, &format!("{path}/messages")).await;
    let fork = env
        .call(
            Method::POST,
            &format!("{path}/fork"),
            Some(json!({"message_id": messages[0]["id"]})),
            201,
        )
        .await;
    // A new session starts the fake script over, so the fork gets its own.
    let name = target["name"].as_str().unwrap();
    let _fork_script = set_fake_script(json!({name: [[{"text": "fork reply"}]]}));
    env.daemon.invalidate_peers();
    say(&env, &fork, &target, "try it another way").await;
    let forked = items(
        &env,
        &format!("/sessions/{}/messages", fork["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(forked.last().unwrap()["parts"][0]["text"], "fork reply");
    assert_eq!(handoff(&env, &pending).await["status"], "working");
    assert!(reports(&env, &pending).await.is_empty());
}

#[tokio::test]
async fn mention_turn_does_not_report() {
    let env = server().await;
    let turns = json!([[{"stop": "refusal"}]]);
    let (_script, pending, _target) = scripted(&env, "Handoff Mention", turns).await;
    let (_, session) = accept(&env, &pending).await;
    let other = agent(&env, json!({"space_ids": [pending["space_id"]]})).await;
    say(
        &env,
        &session,
        &other,
        &format!("@{} look", other["id"].as_str().unwrap()),
    )
    .await;
    let after = handoff(&env, &pending).await;
    assert_eq!(after["status"], "failed", "{after}");
    reported(&env, &pending, 1).await;
}

#[tokio::test]
async fn restart_fails_running_handoff() {
    let env = server().await;
    let row = |session: &str| {
        json!({"id": store::id("hof"), "target": {}, "state": "accepted", "status": "working",
            "session_id": session, "agent": {"id": "agt_target"}, "error": null})
    };
    // Another agent's question in `quiet` does not keep that handoff alive.
    let (quiet, asking) = (store::id("ses"), store::id("ses"));
    let (lost, waiting) = (row(&quiet), row(&asking));
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for row in [&lost, &waiting] {
                store::add(&mut db, "handoff", "restart", row)
                    .await
                    .unwrap();
            }
            for (session, agent) in [(&quiet, "agt_other"), (&asking, "agt_target")] {
                let question = json!({"id": store::id("qst"), "session_id": session,
                    "agent_id": agent, "state": "pending", "created_at": store::now()});
                store::add(&mut db, "question", session, &question)
                    .await
                    .unwrap();
            }
            crate::goal::recover().await.unwrap();
            let id = |row: &Value| row["id"].as_str().unwrap().to_owned();
            let (lost, _) = store::get(&mut db, "handoff", &id(&lost)).await.unwrap();
            assert_eq!(lost["status"], "failed", "{lost}");
            assert_eq!(lost["error"], "interrupted by a daemon restart");
            let (waiting, _) = store::get(&mut db, "handoff", &id(&waiting)).await.unwrap();
            assert_eq!(waiting["status"], "working", "{waiting}");
            // Leave no pending card behind for other tests' needs list.
            sqlx::query("DELETE FROM entities WHERE kind='question' AND parent IN (?, ?)")
                .bind(&quiet)
                .bind(&asking)
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
}

#[tokio::test]
async fn refuses_and_hides_an_engine_that_is_not_installed() {
    let env = server().await;
    let (_, fake) = setup(&env, "Handoff Missing Engine").await;
    let command = env.daemon.engine("eng_opencode").unwrap().command.clone();
    let hidden = format!("{command}.hidden");
    fs::rename(&command, &hidden).unwrap();
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            "/handoffs",
            Some(offer_body("agent", &fake, json!({"engine": "opencode"}))),
            &[],
        )
        .await;
    let prompt = lead_prompt(&env, crate::chat::Kind::Agent, &fake, &fake, false, None).await;
    fs::rename(&hidden, &command).unwrap();
    assert_eq!(status, 409, "{body}");
    assert!(body.to_string().contains("not installed"), "{body}");
    assert!(!prompt.0.contains("OpenCode"), "{}", prompt.0);
}

async fn lead_prompt(
    env: &Env,
    kind: crate::chat::Kind,
    external: &str,
    agent: &str,
    resumed: bool,
    hash: Option<&str>,
) -> (String, String) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = crate::chat::ensure(&mut db, kind, external).await.unwrap();
            let (agent, _) = store::get(&mut db, "agent", agent).await.unwrap();
            let engine = env.daemon.engine("eng_fake").unwrap();
            crate::turn::compose(
                &env.daemon,
                &chat,
                &agent,
                engine,
                "Status",
                "",
                resumed,
                hash,
            )
            .await
            .unwrap()
        })
        .await
}

#[tokio::test]
async fn prompt_lists_roster_and_outcomes() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Prompt").await;
    let member = agent(&env, json!({"space_ids": [space]})).await;
    let outside = agent(&env, json!({"name": unique("Aaron")})).await;
    let deaf = agent(&env, json!({"can_receive": false})).await;
    let twin = unique("Aaron");
    let twins = [
        agent(&env, json!({"name": twin})).await,
        agent(&env, json!({"name": twin})).await,
    ];
    let archived = agent(&env, json!({})).await;
    let path = format!("/agents/{}/archive", archived["id"].as_str().unwrap());
    env.call(Method::POST, &path, None, 200).await;
    let lead = member["id"].as_str().unwrap();
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space}/sessions"),
            Some(json!({"mode": "none", "title": "Lead", "lead_agent_id": fake})),
            201,
        )
        .await;
    let session = session["id"].as_str().unwrap();
    let kind = crate::chat::Kind::Session;
    let (cold, hash) = lead_prompt(&env, kind, session, &fake, false, None).await;
    let name = |agent: &Value| agent["name"].as_str().unwrap().to_owned();
    let (here, elsewhere) = cold.split_once("Other agents:").expect("roster");
    let here = here.split_once("Agents in this space:").unwrap().1;
    assert!(
        here.contains(&format!("{} (Reviewer, Other)", name(&member))),
        "{cold}"
    );
    assert!(!here.contains("Fake ("), "lists itself: {here}");
    // Other tests leave many agents behind; the list is capped and sorted by name.
    assert!(elsewhere.contains(&name(&outside)), "{cold}");
    for agent in &twins {
        let line = format!(
            "- {twin} (Reviewer, Other, id {})",
            agent["id"].as_str().unwrap()
        );
        assert!(elsewhere.contains(&line), "{cold}");
    }
    // The lead's own engine counts: a new agent can use it.
    let (_, engines) = elsewhere.split_once("Installed engines:").unwrap();
    assert!(engines.lines().next().unwrap().contains("Fake"), "{cold}");
    assert!(cold.contains("Never say work was handed off") && cold.contains("goal_propose"));
    assert!(!cold.contains(&name(&deaf)) && !cold.contains(&name(&archived)));

    let reservation = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = crate::chat::ensure(&mut db, kind, session).await.unwrap();
            let (agent, _) = store::get(&mut db, "agent", lead).await.unwrap();
            let engine = env.daemon.engine("eng_other").unwrap();
            env.daemon.turns.reserve(&chat, &agent, engine).unwrap()
        })
        .await;
    let (_, busy) = lead_prompt(&env, kind, session, &fake, false, None).await;
    drop(reservation);
    assert_eq!(hash, busy);

    let chat_id = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = crate::chat::ensure(&mut db, kind, session).await.unwrap();
            chat.id().to_owned()
        })
        .await;
    let row = |n: u32, state: &str, status: Value| {
        json!({"id": store::id("hof"), "target": {}, "title": format!("Job {n}"), "state": state,
            "status": status, "result": "found  two\nbugs", "error": "engine crashed",
            "agent": {"name": "Dora"}, "created_at": format!("2026-01-0{n}T00:00:00Z")})
    };
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for row in [
                row(1, "declined", Value::Null),
                row(2, "pending", Value::Null),
                row(3, "accepted", json!("working")),
                row(4, "accepted", json!("done")),
                row(5, "accepted", json!("failed")),
                row(6, "declined", Value::Null),
            ] {
                store::add(&mut db, "handoff", &chat_id, &row)
                    .await
                    .unwrap();
            }
        })
        .await;
    let (warm, warm_hash) = lead_prompt(&env, kind, session, &fake, true, Some(&hash)).await;
    assert_eq!(warm_hash, hash);
    assert!(!warm.contains("Other agents:"), "{warm}");
    for line in [
        "“Job 4” to Dora: done — found two bugs",
        "“Job 5” to Dora: failed — engine crashed",
        "“Job 6” to Dora: declined",
    ] {
        assert!(warm.contains(line), "{warm}");
    }
    assert!(!warm.contains("Job 1"), "more than 5: {warm}");

    // The home chat gets neither block.
    let agent_kind = crate::chat::Kind::Agent;
    let (direct, _) = lead_prompt(&env, agent_kind, &fake, &fake, false, None).await;
    assert!(
        direct.contains("Other agents:") && !direct.contains("goal_propose"),
        "{direct}"
    );
    let previous = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let previous = store::get(&mut db, "home", "home_node").await.ok();
            let home = json!({"id": "home_node", "agent_id": lead, "mode": "none"});
            match &previous {
                Some(_) => store::save(&mut db, &home).await.map(drop).unwrap(),
                None => store::add(&mut db, "home", "node", &home)
                    .await
                    .map(drop)
                    .unwrap(),
            }
            let chat = crate::chat::ensure(&mut db, agent_kind, lead)
                .await
                .unwrap();
            store::add(
                &mut db,
                "handoff",
                chat.id(),
                &row(7, "declined", Value::Null),
            )
            .await
            .unwrap();
            previous
        })
        .await;
    let (home, _) = lead_prompt(&env, agent_kind, lead, lead, true, None).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            match previous {
                Some((previous, _)) => store::save(&mut db, &previous).await.map(drop).unwrap(),
                None => {
                    sqlx::query("DELETE FROM entities WHERE kind='home'")
                        .execute(&mut *db)
                        .await
                        .unwrap();
                }
            }
        })
        .await;
    assert!(home.contains("home chat"), "{home}");
    assert!(
        !home.contains("Other agents:") && !home.contains("Job 7"),
        "{home}"
    );
}

#[tokio::test]
async fn an_accept_over_budget_answers_its_card_and_leaves_no_worktree() {
    let env = server().await;
    let (space, fake) = setup(&env, "Handoff Broke").await;
    let (repo, source) = add_repo(&env, &space).await;
    let origin = repo_session(&env, &space, &fake, &source).await;
    let pending = offer(
        &env,
        "session",
        origin["id"].as_str().unwrap(),
        json!({"engine_id": "eng_other"}),
    )
    .await;
    let cap = format!("/spaces/{space}");
    let (_, _, etag) = env.call_raw(Method::GET, &cap, None, &[]).await;
    let header = [("if-match", etag.as_deref().unwrap())];
    let body = json!({"budget_monthly_usd":0});
    let (status, answer, _) = env.call_raw(Method::PATCH, &cap, Some(body), &header).await;
    assert_eq!(status, 200, "{answer}");
    let before = refs_and_trees(repo.path());
    let id = pending["id"].as_str().unwrap();
    let refused = env
        .call(Method::POST, &format!("/handoffs/{id}/accept"), None, 402)
        .await;
    assert_eq!(refused["code"], "budget_exhausted");
    assert_eq!(refused["scope"], "space");
    assert_eq!(refs_and_trees(repo.path()), before);
    let after = env
        .call(Method::GET, &format!("/handoffs/{id}"), None, 200)
        .await;
    assert_eq!(after["state"], "pending");
}

#[tokio::test]
async fn handoff_card_sits_after_the_agents_words() {
    let env = server().await;
    let (space, _fake) = setup(&env, "Handoff Inline").await;
    let lead = agent(
        &env,
        json!({"name": "Rhea", "engine_id": "eng_fake", "can_lead": true, "space_ids": [space]}),
    )
    .await;
    let lead_id = lead["id"].as_str().unwrap();
    let (_repo, source) = add_repo(&env, &space).await;
    let origin = repo_session(&env, &space, lead_id, &source).await;
    let origin_id = origin["id"].as_str().unwrap();
    let _script = set_fake_script(json!({
        "Rhea": [[
            {
                "mcp": "handoff",
                "args": {
                    "engine_id": "eng_other",
                    "title": "Check migrations",
                    "summary": "Review SQL migrations",
                    "reason": "Specialized reviewer",
                    "brief": "Inspect all SQL migrations"
                }
            },
            {"text": "I can hand this off to Other for migration review."}
        ]]
    }));
    let path = format!("/sessions/{origin_id}/messages");
    send_session_msg(&env, origin_id, &store::id("idem"), "check migrations").await;
    wait_for(
        async || {
            env.call(Method::GET, &path, None, 200).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                })
        },
        "rhea offered handoff",
    )
    .await;
    let msgs = env.call(Method::GET, &path, None, 200).await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        !msgs.iter().any(|m| m["author"]["kind"] == "system"
            && m["parts"]
                .as_array()
                .is_some_and(|p| p.iter().any(|part| part["card"] == "handoff"))),
        "handoff card must not be a system message: {msgs:?}"
    );
    let reply = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .unwrap();
    let parts = reply["parts"].as_array().unwrap();
    let text_at = parts
        .iter()
        .position(|p| {
            p["type"] == "text"
                && p["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("I can hand this off"))
        })
        .expect("agent explanation text");
    let card_at = parts
        .iter()
        .position(|p| p["type"] == "card" && p["card"] == "handoff")
        .expect("handoff card inside agent reply");
    assert!(
        card_at > text_at,
        "handoff card must follow explanation: {parts:?}"
    );
    assert!(
        !parts.iter().any(|p| p["type"] == "text"
            && p["text"]
                .as_str()
                .is_some_and(|t| t.starts_with("Offered handoff:"))),
        "no synthetic Offered handoff text on agent message: {parts:?}"
    );
}
