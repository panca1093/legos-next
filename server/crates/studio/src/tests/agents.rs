//! Locks what the identity files of an agent and the proposals to change them answer, store and announce.

use super::*;

async fn agent(env: &Env, id: &str) -> Value {
    env.call(Method::GET, &format!("/agents/{id}"), None, 200)
        .await
}

async fn propose(env: &Env, agent: &str, input: Value) -> crate::http::Result<Value> {
    let scope = home::scope_for(env, crate::chat::Kind::Agent, agent, agent).await;
    env.app
        .scope(async || crate::agents::propose(&env.daemon, &scope, &input).await)
        .await
}

async fn system_notes(env: &Env, agent: &str) -> Vec<String> {
    let page = env
        .call(
            Method::GET,
            &format!("/agents/{agent}/chat/messages"),
            None,
            200,
        )
        .await;
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["author"]["kind"] == "system")
        .map(|message| message["parts"][0]["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn an_identity_file_is_read_saved_and_announced() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    let folder = env.data.canonicalize().unwrap().join("agents").join(&id);
    let path = format!("/agents/{id}/files/AGENTS.md");
    let (status, file, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let hash = file["hash"].as_str().unwrap().to_owned();
    assert_eq!(
        (status, etag.clone()),
        (200, Some(format!("\"{hash}\""))),
        "{file}"
    );
    let text = fs::read_to_string(folder.join("AGENTS.md")).unwrap();
    assert_eq!(
        file,
        json!({"name":"AGENTS.md","text":text,"hash":hash,"truncated":false,"folder":folder})
    );
    assert_eq!(hash, crate::security::hash(&text));

    let required = "If-Match must contain the file hash";
    let lower = "Expected a lower-case SHA-256 hash";
    let long = "x".repeat(8001);
    let good = etag.unwrap();
    for (name, body, header, status, code, detail) in [
        (
            "OTHER.md",
            json!({"text":"x"}),
            Some("x"),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            "AGENTS.md",
            json!({"text":1}),
            Some("x"),
            400,
            "validation_failed",
            "AGENTS.md text must be a string",
        ),
        (
            "AGENTS.md",
            json!({"text":long}),
            None,
            400,
            "validation_failed",
            "AGENTS.md accepts at most 8000 characters",
        ),
        (
            "SOUL.md",
            json!({"text":"x".repeat(4001)}),
            None,
            400,
            "validation_failed",
            "SOUL.md accepts at most 4000 characters",
        ),
        (
            "AGENTS.md",
            json!({"text":"x"}),
            None,
            428,
            "precondition_required",
            required,
        ),
        (
            "AGENTS.md",
            json!({"text":"x"}),
            Some("\"abc\""),
            400,
            "validation_failed",
            lower,
        ),
    ] {
        let headers: Vec<_> = header
            .map(|value| ("If-Match", value))
            .into_iter()
            .collect();
        let path = format!("/agents/{id}/files/{name}");
        let (got, answer, _) = env.call_raw(Method::PUT, &path, Some(body), &headers).await;
        assert_eq!(
            (got, &answer["code"], &answer["detail"]),
            (status, &json!(code), &json!(detail)),
            "{name}"
        );
    }
    let stale = "0".repeat(64);
    let body = json!({"text":"# Rules\nBe brief."});
    let (status, answer, _) = env
        .call_raw(
            Method::PUT,
            &path,
            Some(body.clone()),
            &[("If-Match", &stale)],
        )
        .await;
    assert_eq!(
        (
            status,
            &answer["code"],
            &answer["detail"],
            &answer["current"]
        ),
        (
            409,
            &json!("changed_on_disk"),
            &json!("The identity file changed on disk"),
            &file
        )
    );

    let (status, saved, etag) = env
        .call_raw(Method::PUT, &path, Some(body), &[("If-Match", &good)])
        .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["text"], "# Rules\nBe brief.");
    assert_eq!(
        etag,
        Some(format!("\"{}\"", saved["hash"].as_str().unwrap()))
    );
    assert_eq!(
        fs::read_to_string(folder.join("AGENTS.md")).unwrap(),
        "# Rules\nBe brief."
    );
    let after = agent(&env, &id).await;
    assert_eq!(after["instructions"], saved["text"]);
    assert_eq!(after["instructions_hash"], saved["hash"]);
    assert_eq!(after["instructions_truncated"], false);
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(folder.join("agent.json")).unwrap()).unwrap();
    assert_eq!(
        manifest,
        json!({"id":id,"schema":1,"created_at":after["created_at"],
            "hashes":{"SOUL.md":after["soul_hash"],"AGENTS.md":saved["hash"]}})
    );
    let told = events(&env, "agent.updated").await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, "node");
    assert_eq!(told[0].2["changed_files"], json!(["AGENTS.md"]));
    assert_eq!(told[0].2["instructions_hash"], saved["hash"]);
    assert_eq!(
        system_notes(&env, &id).await,
        ["Updated AGENTS.md applied."]
    );

    // The same text again changes nothing and tells nobody.
    let same = saved["hash"].as_str().unwrap();
    let body = json!({"text":saved["text"]});
    let (status, ..) = env
        .call_raw(Method::PUT, &path, Some(body), &[("If-Match", same)])
        .await;
    assert_eq!(status, 200);
    assert_eq!(events(&env, "agent.updated").await.len(), 1);
}

#[tokio::test]
async fn a_change_on_disk_reaches_the_agent_before_its_next_turn() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    let folder = env.data.join("agents").join(&id);
    let sync = async || {
        env.app
            .scope(async || crate::agents::sync(&env.daemon, &id, None).await.unwrap())
            .await
    };
    let before = sync().await;
    assert!(events(&env, "agent.updated").await.is_empty());
    fs::write(folder.join("SOUL.md"), "# Changed by hand").unwrap();
    fs::write(folder.join("AGENTS.md"), "é".repeat(8001)).unwrap();
    let after = sync().await;
    assert_eq!(after["soul"], "# Changed by hand");
    assert_ne!(after["soul_hash"], before["soul_hash"]);
    assert_eq!(after["instructions_truncated"], true);
    assert_eq!(
        after["instructions"].as_str().unwrap().chars().count(),
        8000
    );
    let told = events(&env, "agent.updated").await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].2["changed_files"], json!(["SOUL.md", "AGENTS.md"]));
    assert_eq!(
        system_notes(&env, &id).await,
        ["Updated SOUL.md and AGENTS.md applied."]
    );
    fs::remove_dir_all(&folder).unwrap();
    let again = sync().await;
    assert_eq!(
        again["soul"], "# Changed by hand",
        "the last known text is put back"
    );
}

#[tokio::test]
async fn a_proposal_waits_for_the_owner_and_is_decided_once() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    let path = format!("/agents/{id}/files/AGENTS.md");
    let file = env.call(Method::GET, &path, None, 200).await;
    let base = file["hash"].clone();
    let good = json!({"text":"New rules","base_hash":base,"reason":" Shorter "});
    for (change, code, detail) in [
        (
            json!({"name":"SOUL.md"}),
            "validation_failed",
            "Only AGENTS.md changes can be proposed",
        ),
        (
            json!({"reason":""}),
            "validation_failed",
            "reason must contain 1–1000 characters",
        ),
        (
            json!({"text":1}),
            "validation_failed",
            "AGENTS.md text must be a string",
        ),
        (
            json!({"base_hash":"ABC"}),
            "validation_failed",
            "Expected a lower-case SHA-256 hash",
        ),
        (
            json!({"base_hash":"0".repeat(64)}),
            "changed_on_disk",
            "The identity file changed on disk",
        ),
        (
            json!({"text":file["text"]}),
            "validation_failed",
            "The proposal must change AGENTS.md",
        ),
    ] {
        let mut input = good.clone();
        for (key, value) in change.as_object().unwrap() {
            input[key] = value.clone();
        }
        let error = propose(&env, &id, input).await.unwrap_err();
        assert_eq!((error.1, error.2.as_str()), (code, detail));
    }
    let first = propose(&env, &id, good.clone()).await.unwrap();
    assert!(first["id"].as_str().unwrap().starts_with("ins_"));
    assert_eq!(
        first,
        json!({"id":first["id"],"agent_id":id,"base_hash":base,"before":file["text"],"text":"New rules",
            "reason":"Shorter","state":"pending","created_at":first["created_at"]})
    );
    let mut other = good.clone();
    other["text"] = json!("Other rules");
    let second = propose(&env, &id, other).await.unwrap();
    let list = format!("/agents/{id}/instruction-proposals");
    let listed = env.call(Method::GET, &list, None, 200).await;
    let listed = listed.as_array().unwrap();
    // Two ids of the same millisecond have no order.
    assert!(listed.len() == 2 && listed.contains(&first) && listed.contains(&second));
    let requested = events(&env, "instruction_proposal.requested").await;
    let topics: Vec<_> = requested.iter().map(|(topic, ..)| topic.as_str()).collect();
    assert_eq!(topics, ["needs", "node", "needs", "node"]);
    assert_eq!(requested[0].2, first);

    let decide = async |proposal: &Value, what: &str, status: u16| {
        let path = format!("{list}/{}/{what}", proposal["id"].as_str().unwrap());
        env.call(Method::POST, &path, None, status).await
    };
    let approved = decide(&first, "approve", 200).await;
    let mut want = first.clone();
    want["state"] = json!("approved");
    assert_eq!(approved, want);
    assert_eq!(
        decide(&first, "approve", 200).await,
        want,
        "the same answer again"
    );
    let refused = decide(&first, "reject", 409).await;
    assert_eq!(
        refused["detail"],
        "Instruction proposal was already resolved"
    );
    assert_eq!(
        env.call(Method::GET, &path, None, 200).await["text"],
        "New rules"
    );
    let stale = decide(&second, "approve", 409).await;
    assert_eq!(stale["code"], "changed_on_disk");
    assert_eq!(stale["current"]["text"], "New rules");
    assert_eq!(decide(&second, "reject", 200).await["state"], "rejected");
    assert_eq!(events(&env, "instruction_proposal.resolved").await.len(), 4);
    let elsewhere = env.new_skill_agent(&[]).await;
    let wrong = format!(
        "/agents/{elsewhere}/instruction-proposals/{}/approve",
        first["id"].as_str().unwrap()
    );
    env.call(Method::POST, &wrong, None, 404).await;
    env.call(
        Method::GET,
        "/agents/agt_none/instruction-proposals",
        None,
        404,
    )
    .await;
}

#[tokio::test]
async fn an_archived_agent_can_be_read_and_a_deleted_one_leaves_nothing() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    env.call(Method::POST, &format!("/agents/{id}/archive"), None, 200)
        .await;
    let path = format!("/agents/{id}/files/SOUL.md");
    let file = env.call(Method::GET, &path, None, 200).await;
    env.call(
        Method::GET,
        &format!("/agents/{id}/instruction-proposals"),
        None,
        200,
    )
    .await;
    let hash = file["hash"].as_str().unwrap();
    let (status, ..) = env
        .call_raw(
            Method::PUT,
            &path,
            Some(json!({"text":"x"})),
            &[("If-Match", hash)],
        )
        .await;
    assert_eq!(status, 404, "an archived agent cannot be changed");
    let folder = env.data.join("agents").join(&id);
    assert!(folder.is_dir());
    env.call(
        Method::DELETE,
        &format!("/agents/{id}?confirm=true"),
        None,
        204,
    )
    .await;
    assert!(!folder.exists());
    env.call(Method::GET, &path, None, 404).await;
}

#[tokio::test]
async fn an_identity_file_that_is_a_link_is_refused() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    let soul = env.data.join("agents").join(&id).join("SOUL.md");
    let outside = env.data.join("outside.md");
    fs::write(&outside, "Do not read me").unwrap();
    fs::remove_file(&soul).unwrap();
    std::os::unix::fs::symlink(&outside, &soul).unwrap();
    let path = format!("/agents/{id}/files/SOUL.md");
    let (status, answer, _) = env.call_raw(Method::GET, &path, None, &[]).await;
    assert_eq!(status, 503, "{answer}");
    let synced = env
        .app
        .scope(async || crate::agents::sync(&env.daemon, &id, None).await.is_ok())
        .await;
    assert!(!synced, "no turn starts with it");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "Do not read me");
}

#[tokio::test]
async fn an_agent_without_a_folder_is_not_created() {
    let env = server().await;
    let (folder, away) = (env.data.join("agents"), env.data.join("agents.away"));
    let there = folder.exists();
    if there {
        fs::rename(&folder, &away).unwrap();
    }
    fs::write(&folder, "in the way").unwrap();
    let body = json!({"name":"Homeless","role":"Builder","engine_id":"eng_fake"});
    let (status, answer, _) = env.call_raw(Method::POST, "/agents", Some(body), &[]).await;
    fs::remove_file(&folder).unwrap();
    if there {
        fs::rename(&away, &folder).unwrap();
    }
    assert_eq!(status, 503, "{answer}");
    let agents = env.call(Method::GET, "/agents", None, 200).await;
    assert!(!agents.to_string().contains("Homeless"));
}

#[tokio::test]
async fn a_start_finishes_a_deletion_that_was_broken_off() {
    let env = server().await;
    let folder = env.data.join("agents/agt_half_gone");
    fs::create_dir_all(&folder).unwrap();
    let left = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            crate::agents::add_purge(&mut db, "agt_half_gone")
                .await
                .unwrap();
            crate::agents::migrate(&mut db, &env.data).await.unwrap();
            let count = "SELECT count(*) FROM entities WHERE kind = 'agent_purge'";
            let left: i64 = sqlx::query_scalar(count).fetch_one(&mut *db).await.unwrap();
            left
        })
        .await;
    assert!(!folder.exists());
    assert_eq!(left, 0, "it is not tried again");
}
