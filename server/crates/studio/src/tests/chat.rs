//! Chats and sessions: what a client sends, gets back, finds again and is told about.

use super::*;
use crate::chat::{Chat, Kind};

/// Sends with a key of its own.
pub(super) async fn send(env: &Env, path: &str, body: Value) -> (u16, Value) {
    let (status, answer, _) = env
        .call_raw(
            Method::POST,
            path,
            Some(body),
            &[("Idempotency-Key", &store::id("idem"))],
        )
        .await;
    (status, answer)
}

pub(super) async fn items(env: &Env, path: &str) -> Vec<Value> {
    let page = env.call(Method::GET, path, None, 200).await;
    page["items"].as_array().unwrap().clone()
}

pub(super) async fn session(env: &Env, space: &str, lead: &str, title: &str) -> String {
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space}/sessions"),
            Some(json!({"title": title, "mode": "none", "lead_agent_id": lead})),
            201,
        )
        .await;
    session["id"].as_str().unwrap().to_owned()
}

/// Changes a stored record behind the back of the server.
pub(super) async fn edit(env: &Env, kind: &str, id: &str, change: impl FnOnce(&mut Value)) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut data, _) = store::get(&mut db, kind, id).await.unwrap();
            change(&mut data);
            store::save(&mut db, &data).await.unwrap();
        })
        .await;
}

async fn stored(env: &Env, kind: &str, id: &str) -> Value {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::get(&mut db, kind, id).await.unwrap().0
        })
        .await
}

pub(super) async fn seed(env: &Env, kind: &str, parent: &str, data: Value) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(&mut db, kind, parent, &data).await.unwrap();
        })
        .await;
}

fn file(path: &str, data: &str) -> Value {
    json!({"path": path, "data": data})
}

fn attach(kind: &str, files: Vec<Value>) -> Value {
    json!({"text": "hi", "attachments": [{"name": "a", "kind": kind, "files": files}]})
}

#[tokio::test]
async fn a_refused_message_says_why_and_leaves_nothing_behind() {
    let env = server().await;
    let (_, _, _, id) = setup_proposal_session(&env).await;
    let path = format!("/sessions/{id}/messages");
    let quote = |quote: Value| json!({"text": "hi", "quotes": [quote]});
    let one = |path: &str| attach("file", vec![file(path, "aGk=")]);
    let unique = "Attachment paths must be unique relative paths";
    let shape = "Expected a file or a folder with files";
    let many = (0..129).map(|n| file(&n.to_string(), "")).collect();
    let big = "A".repeat(3_900_000);
    let cases = [
        (json!({"text": 1}), "text must be a string"),
        (json!({}), "Enter a message or attach a file"),
        // The framework makes a blank text null before the handler sees it.
        (json!({"text": "  "}), "text must be a string"),
        (
            json!({"text": "", "attachments": []}),
            "text must be a string",
        ),
        (
            json!({"text": "é".repeat(20_001)}),
            "Message text exceeds 20,000 characters",
        ),
        (
            json!({"text": "hi", "delivery": "later"}),
            "delivery must be 'queue' or 'interrupt'",
        ),
        (
            json!({"text": "hi", "quotes": "no"}),
            "quotes must be an array",
        ),
        (
            json!({"text": "hi", "quotes": [{}, {}, {}, {}, {}]}),
            "A message can include up to 4 quotes",
        ),
        (quote(json!("no")), "Each quote must be an object"),
        (
            quote(json!({"text": " "})),
            "Each quote must include non-empty text",
        ),
        (
            quote(json!({"text": "a", "message_id": 1})),
            "quote message_id must be a string",
        ),
        (
            quote(json!({"text": "a", "message_id": "m".repeat(129)})),
            "quote message_id exceeds 128 characters",
        ),
        (
            quote(json!({"text": "a".repeat(4001)})),
            "Quote text exceeds 4,000 characters",
        ),
        (
            json!({"text": "hi", "attachments": {}}),
            "attachments must be an array",
        ),
        (
            json!({"text": "hi", "attachments": [1, 2, 3, 4, 5, 6, 7]}),
            "This conversation does not accept these attachments",
        ),
        (
            json!({"text": "hi", "attachments": [{"kind": "file"}]}),
            "name must contain 1–255 characters",
        ),
        (attach("link", vec![file("a", "aGk=")]), shape),
        (attach("folder", vec![]), shape),
        (
            attach("file", vec![file("a", "aGk="), file("b", "aGk=")]),
            shape,
        ),
        (
            attach("folder", many),
            "A message can attach up to 128 files",
        ),
        (one("../a"), unique),
        (one("/a"), unique),
        (one("a/b"), unique),
        (attach("folder", vec![file("a/../../b", "aGk=")]), unique),
        (attach("folder", vec![file("a/./b", "aGk=")]), unique),
        (attach("folder", vec![file("a//b", "aGk=")]), unique),
        (attach("folder", vec![file(".git/config", "aGk=")]), unique),
        (attach("folder", vec![file("a\\b", "aGk=")]), unique),
        (attach("folder", vec![file("a\0b", "aGk=")]), unique),
        (
            attach("folder", vec![file("a", "aGk="), file("a", "aGk=")]),
            unique,
        ),
        (
            attach("folder", vec![file("a/b", "aGk="), file("a", "aGk=")]),
            "An attachment file conflicts with a folder path",
        ),
        (
            attach("file", vec![json!({"path": "a"})]),
            "Attachment is missing base64 data",
        ),
        (
            attach("file", vec![file("a", "%")]),
            "Attachment contains invalid base64",
        ),
        (
            attach(
                "folder",
                vec![file("a", &big), file("b", &big), file("c", &big)],
            ),
            "Message attachments exceed 8 MiB",
        ),
    ];
    for (body, detail) in cases {
        let (status, answer) = send(&env, &path, body).await;
        assert_eq!(
            (status, &answer["code"], &answer["detail"]),
            (400, &json!("validation_failed"), &json!(detail)),
        );
    }
    let long = "k".repeat(129);
    for headers in [
        vec![],
        vec![("Idempotency-Key", " ")],
        vec![("Idempotency-Key", &*long)],
    ] {
        let (status, answer, _) = env
            .call_raw(Method::POST, &path, Some(json!({"text": "hi"})), &headers)
            .await;
        assert_eq!(
            (status, &answer["detail"]),
            (400, &json!("Idempotency-Key must contain 1–128 characters"))
        );
    }
    let (status, _) = send(&env, "/sessions/ses_none/messages", json!({"text": "hi"})).await;
    assert_eq!(status, 404);
    assert!(items(&env, &path).await.is_empty());
    assert!(items(&env, "/runs").await.is_empty());
}

#[tokio::test]
async fn the_same_key_gets_the_same_answer_and_sends_nothing_again() {
    let env = server().await;
    let (_, kai, _, id) = setup_proposal_session(&env).await;
    let path = format!("/sessions/{id}/messages");
    let post = async |path: &str, text: &str| {
        let body = Some(json!({"text": text}));
        let key = [("Idempotency-Key", "same")];
        let (status, answer, _) = env.call_raw(Method::POST, path, body, &key).await;
        (status, answer)
    };
    let first = post(&path, "/memory").await;
    assert_eq!(first.0, 202);
    assert_eq!(post(&path, "/memory").await, first);
    assert_eq!(items(&env, &path).await.len(), 2);

    let direct = format!("/agents/{kai}/chat/messages");
    for (path, text) in [(&path, "/goal"), (&direct, "/memory")] {
        let (status, answer) = post(path, text).await;
        assert_eq!(
            (status, &answer["code"], &answer["detail"]),
            (
                409,
                &json!("idempotency_conflict"),
                &json!("This key was used for a different message")
            )
        );
    }
}

#[tokio::test]
async fn commands_are_answered_without_a_turn() {
    let env = server().await;
    let (_, kai, _, id) = setup_proposal_session(&env).await;
    edit(&env, "agent", &kai, |agent| {
        agent["skills"] = json!(["guide", "lint"]);
    })
    .await;
    let session = format!("/sessions/{id}/messages");
    let direct = format!("/agents/{kai}/chat/messages");
    let in_session = "Available commands: /agent, /goal, /memory, /cost";
    let in_direct = "Available commands: /soul, /skills, /memory, /engine [engine_id]";
    for (path, text, reply) in [
        (&session, "/agent", "Kai"),
        (&session, "/goal", "No active goal"),
        (&session, "/memory", "No saved notes"),
        (&session, "/cost", "No cost reported"),
        (&session, "/soul", in_session),
        (&session, "/engine eng_other", in_session),
        (&direct, "/skills", "guide, lint"),
        (&direct, "/memory", "No saved notes"),
        (&direct, "/engine", "Fake"),
        (&direct, "/engine eng_other", "Engine set to Other"),
        (&direct, "/engine", "Other"),
        (&direct, "/agent", in_direct),
    ] {
        let (status, answer) = send(&env, path, json!({"text": text})).await;
        assert_eq!(
            (status, &answer["routed_to"], &answer["answered_card"]),
            (202, &json!([]), &Value::Null),
            "{text}"
        );
        let last = items(&env, &format!("{path}?latest=true&limit=1")).await;
        assert_eq!(last[0]["author"], json!({"kind": "system"}), "{text}");
        assert_eq!(last[0]["parts"], json!([{"type": "text", "text": reply}]));
    }
    let (status, _) = send(&env, &direct, json!({"text": "/engine eng_none"})).await;
    assert_eq!(status, 404);
    assert!(items(&env, "/runs").await.is_empty());
    let changed = events(&env, "agent.updated").await;
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].0, "node");
    assert_eq!(changed[0].2["engine_id"], "eng_other");
}

#[tokio::test]
async fn a_message_goes_to_the_lead_or_to_the_agents_it_names() {
    let env = server().await;
    let (space, kai, tess, id) = setup_proposal_session(&env).await;
    let outside = env.new_skill_agent(&[]).await;
    edit(&env, "agent", &outside, |agent| {
        agent["name"] = json!("Out")
    })
    .await;
    let pick = async |kind: Kind, external: &str, text: &str| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let chat = crate::chat::ensure(&mut db, kind, external).await?;
                let agents = crate::chat::pick_targets(&mut db, &chat, text).await?;
                Ok::<_, crate::http::Error>(
                    agents
                        .iter()
                        .map(|agent| store::field(agent, "id").to_owned())
                        .collect::<Vec<_>>(),
                )
            })
            .await
            .map_err(|error| (error.0.as_u16(), error.1, error.2))
    };
    let by_id = format!("ask @{tess}.");
    for (text, want) in [
        ("hello", vec![&kai]),
        ("mail me@tess", vec![&kai]),
        ("@nobody and @", vec![&kai]),
        ("hey @TESS, look", vec![&tess]),
        (&by_id, vec![&tess]),
        ("@tess @Kai @tess!", vec![&tess, &kai]),
    ] {
        let got = pick(Kind::Session, &id, text).await.unwrap();
        assert_eq!(got.iter().collect::<Vec<_>>(), want, "{text}");
    }
    assert_eq!(
        pick(Kind::Agent, &kai, "@Tess hi").await,
        Ok(vec![kai.clone()])
    );
    assert_eq!(
        pick(Kind::Session, &id, "@Kai and @Out").await,
        Err((
            422,
            "outside_space",
            "Mentioned agent is outside this space".into()
        ))
    );
    for (lead, detail) in [
        (json!(outside), "Assign a lead who belongs to this space"),
        (Value::Null, "Add a lead agent to this space"),
    ] {
        edit(&env, "session", &id, |data| data["lead_agent_id"] = lead).await;
        assert_eq!(
            pick(Kind::Session, &id, "hi").await,
            Err((409, "invalid_transition", detail.into()))
        );
        assert_eq!(
            pick(Kind::Session, &id, "@Tess").await,
            Ok(vec![tess.clone()])
        );
    }
    edit(&env, "space", &space, |data| data["archived"] = json!(true)).await;
    assert!(pick(Kind::Session, &id, "@Tess").await.is_err());
}

#[tokio::test]
async fn the_first_text_names_a_session_without_a_title() {
    let env = server().await;
    let (space, kai, _, named) = setup_proposal_session(&env).await;
    let id = session(&env, &space, &kai, " ").await;
    let title = async |id: &str| {
        let data = env
            .call(Method::GET, &format!("/sessions/{id}"), None, 200)
            .await;
        data["title"].as_str().unwrap().to_owned()
    };
    assert_eq!(title(&id).await, "New session");
    let long = format!("/memory {}", "é".repeat(100));
    let path = format!("/sessions/{id}/messages");
    send(&env, &path, json!({"text": long})).await;
    let want: String = long.chars().take(72).collect();
    assert_eq!(title(&id).await, want);
    let told = events(&env, "session.updated").await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, format!("space:{space}"));
    assert_eq!(told[0].2["title"], want);

    send(&env, &path, json!({"text": "/goal"})).await;
    assert_eq!(title(&id).await, want);
    send(
        &env,
        &format!("/sessions/{named}/messages"),
        json!({"text": "/goal"}),
    )
    .await;
    assert_eq!(title(&named).await, "Interactive proposals");
}

#[tokio::test]
async fn messages_are_read_in_pages() {
    let env = server().await;
    let (_, _, _, id) = setup_proposal_session(&env).await;
    let path = format!("/sessions/{id}/messages");
    for text in ["/agent", "/goal"] {
        send(&env, &path, json!({"text": text})).await;
    }
    let all = items(&env, &path).await;
    assert_eq!(all.len(), 4);
    assert!(all.is_sorted_by_key(|message| message["seq"].as_i64()));
    let after = all[0]["seq"].as_i64().unwrap();
    for (query, want) in [
        ("limit=2".to_owned(), &all[..2]),
        ("limit=2&latest=true".to_owned(), &all[2..]),
        (format!("after_seq={after}&limit=2"), &all[1..3]),
        (format!("after_seq={after}&latest=true"), &all[1..]),
    ] {
        assert_eq!(
            items(&env, &format!("{path}?{query}")).await,
            want,
            "{query}"
        );
    }
    for (query, detail) in [
        ("limit=x", "Invalid limit"),
        ("limit=0", "Invalid after_seq, limit or latest"),
        ("limit=201", "Invalid after_seq, limit or latest"),
        ("latest=1", "Invalid after_seq, limit or latest"),
    ] {
        let bad = env
            .call(Method::GET, &format!("{path}?{query}"), None, 400)
            .await;
        assert_eq!(bad["detail"], detail);
    }
}

#[tokio::test]
async fn sessions_are_listed_in_pages_and_found_by_their_words() {
    let env = server().await;
    let (space, kai, _, first) = setup_proposal_session(&env).await;
    // Lists go by id, and ids of one millisecond have no order.
    tokio::time::sleep(Duration::from_millis(5)).await;
    let second = session(&env, &space, &kai, "Second").await;
    let (other, ..) = setup_proposal_session(&env).await;
    let path = format!("/sessions/{first}/messages");
    send(
        &env,
        &path,
        json!({"text": format!("/goal {}", "z".repeat(300))}),
    )
    .await;
    seed(
        &env,
        "permission",
        &first,
        json!({"id": "prm_1", "state": "pending"}),
    )
    .await;
    seed(
        &env,
        "permission",
        &first,
        json!({"id": "prm_2", "state": "resolved"}),
    )
    .await;

    let list = format!("/spaces/{space}/sessions");
    let page = env
        .call(Method::GET, &format!("{list}?limit=1"), None, 200)
        .await;
    assert_eq!(page["next_cursor"], first);
    let row = &page["items"][0];
    assert_eq!(row["session_id"], first);
    assert_eq!(
        [
            &row["messages"],
            &row["needs"],
            &row["busy"],
            &row["in_history"]
        ],
        [&json!(2), &json!(1), &json!(false), &json!(false)]
    );
    assert_eq!(row["snippet"], "No active goal");
    assert!(row["last_message_at"].is_string());
    let page = env
        .call(
            Method::GET,
            &format!("{list}?limit=1&cursor={first}"),
            None,
            200,
        )
        .await;
    assert_eq!(page["next_cursor"], Value::Null);
    assert_eq!(page["items"][0]["session_id"], second);
    assert_eq!(page["items"][0]["snippet"], Value::Null);

    // A session whose worktree is gone is history, whatever its record says.
    edit(&env, "session", &second, |data| {
        data["worktree_id"] = json!("wt_gone");
    })
    .await;
    let rows = items(&env, &format!("{list}?worktree_id=wt_gone")).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["in_history"], true);

    let found = async |query: &str| {
        items(&env, &format!("/history?{query}"))
            .await
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(found("q=NO%20ACTIVE").await, std::slice::from_ref(&first));
    assert_eq!(found("q=seCond").await, std::slice::from_ref(&second));
    assert_eq!(
        found("worktree_id=wt_gone").await,
        std::slice::from_ref(&second)
    );
    assert_eq!(found("q=interactive").await.len(), 2);
    assert_eq!(found("q=interactive&limit=1").await.len(), 1);
    assert_eq!(found(&format!("space_id={other}")).await.len(), 1);
    edit(&env, "space", &space, |data| data["archived"] = json!(true)).await;
    assert!(found("q=second").await.is_empty());
}

#[tokio::test]
async fn a_session_is_renamed_put_away_and_given_a_new_lead() {
    let env = server().await;
    let (space, kai, _, id) = setup_proposal_session(&env).await;
    let new = env.new_skill_agent(&[]).await;
    let path = format!("/sessions/{id}");
    let patch = async |body: Value| {
        let (status, answer, _) = env.call_raw(Method::PATCH, &path, Some(body), &[]).await;
        (status, answer)
    };
    edit(&env, "session", &id, |data| {
        data["updated_at"] = json!("old")
    })
    .await;
    let (status, away) = patch(json!({"in_history": true})).await;
    assert_eq!((status, &away["in_history"]), (200, &json!(true)));
    assert_eq!(away["updated_at"], "old");
    let (_, named) = patch(json!({"title": " New name "})).await;
    assert_eq!(named["title"], "New name");
    assert_ne!(named["updated_at"], "old");
    let (_, led) = patch(json!({"lead_agent_id": new})).await;
    assert_eq!(led["lead_agent_id"], json!(new));
    let members = stored(&env, "space", &space).await["agent_ids"].clone();
    assert!(members.as_array().unwrap().contains(&json!(new)));

    let topics: Vec<String> = events(&env, "session.updated")
        .await
        .into_iter()
        .map(|(topic, ..)| topic)
        .collect();
    let (space_topic, own) = (format!("space:{space}"), format!("session:{id}"));
    assert_eq!(
        topics,
        [&space_topic, &own]
            .repeat(3)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>()
    );

    for (body, detail) in [
        (json!({"title": " "}), "title must contain 1–120 characters"),
        (
            json!({"title": "a".repeat(121)}),
            "title must contain 1–120 characters",
        ),
        (json!({"in_history": 1}), "in_history must be a boolean"),
    ] {
        let (status, answer) = patch(body).await;
        assert_eq!((status, &answer["detail"]), (400, &json!(detail)));
    }
    let slot = {
        let agent = stored(&env, "agent", &kai).await;
        let chat = Chat {
            kind: Kind::Session,
            data: stored(&env, "session", &id).await,
        };
        let engine = env.daemon.engine("eng_fake").unwrap();
        env.daemon.turns.reserve(&chat, &agent, engine).unwrap()
    };
    for (body, detail) in [
        (
            json!({"lead_agent_id": kai}),
            "Stop the current turn before changing the lead",
        ),
        (
            json!({"in_history": true}),
            "A running session stays in the sidebar until it finishes",
        ),
    ] {
        let (status, answer) = patch(body).await;
        assert_eq!((status, &answer["detail"]), (409, &json!(detail)));
    }
    drop(slot);
    let gone = json!({"id": "wt_gone", "state": "removed", "path": "/nowhere"});
    seed(&env, "worktree", "src_x", gone).await;
    edit(&env, "session", &id, |data| {
        data["worktree_id"] = json!("wt_gone")
    })
    .await;
    let (status, answer) = patch(json!({"in_history": false})).await;
    assert_eq!(
        (status, &answer["detail"]),
        (
            409,
            &json!("This session's worktree is no longer available")
        )
    );
    let first = env
        .call(
            Method::POST,
            &format!("{path}/fork"),
            Some(json!({"message_id": "msg_x"})),
            409,
        )
        .await;
    assert_eq!(first["detail"], answer["detail"]);
}

#[tokio::test]
async fn a_session_that_cannot_start_leaves_nothing_behind() {
    let env = server().await;
    let (space, kai, tess, _) = setup_proposal_session(&env).await;
    let (other, ..) = setup_proposal_session(&env).await;
    let repo = tempfile::tempdir().unwrap();
    let run_git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(repo.path())
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
        String::from_utf8(done.stdout).unwrap()
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["commit", "--allow-empty", "-m", "init"]);
    let add = async |space: &str| {
        let source = env
            .call(
                Method::POST,
                &format!("/spaces/{space}/sources"),
                Some(json!({"kind": "repo", "name": "app", "path": repo.path()})),
                201,
            )
            .await;
        source["id"].as_str().unwrap().to_owned()
    };
    let (source, foreign) = (add(&space).await, add(&other).await);
    let list = format!("/spaces/{space}/sessions");
    let before = items(&env, &list).await.len();
    let ask = |mode: &str, extra: Value| {
        let mut body = json!({"mode": mode, "source_id": source, "lead_agent_id": kai});
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    seed(
        &env,
        "worktree",
        &source,
        json!({"id": "wt_away", "source_id": source, "state": "active", "path": "/nowhere"}),
    )
    .await;
    seed(
        &env,
        "worktree",
        &source,
        json!({"id": "wt_done", "source_id": source, "state": "removed", "path": "/nowhere"}),
    )
    .await;
    for (body, status, code, detail) in [
        (
            ask("fly", json!({})),
            400,
            "validation_failed",
            "Unknown session mode",
        ),
        (
            json!({}),
            400,
            "validation_failed",
            "mode must contain 1–12 characters",
        ),
        (
            ask("none", json!({"title": "a".repeat(121)})),
            400,
            "validation_failed",
            "Title is limited to 120 characters",
        ),
        (
            ask("branch", json!({"source_id": foreign})),
            422,
            "outside_space",
            "Pick a repository attached to this space",
        ),
        (
            ask("checkout", json!({"branch": "other"})),
            409,
            "invalid_transition",
            "Switch to the requested branch first",
        ),
        (
            ask("reuse", json!({"worktree_id": "wt_done"})),
            422,
            "outside_space",
            "Pick an active worktree from this repository",
        ),
        (
            ask("reuse", json!({"worktree_id": "wt_away"})),
            409,
            "invalid_transition",
            "The worktree is no longer available",
        ),
    ] {
        let answer = env.call(Method::POST, &list, Some(body), status).await;
        assert_eq!(
            (&answer["code"], &answer["detail"]),
            (&json!(code), &json!(detail))
        );
    }
    // Git is done, then the record is refused: the new worktree and its branch go away again.
    let paths = env.daemon.terminal_paths.lock().await;
    let late = env.call(
        Method::POST,
        &list,
        Some(ask("branch", json!({"branch": "late"}))),
        409,
    );
    let moved = async {
        wait_for(
            || async { run_git(&["worktree", "list"]).lines().count() == 2 },
            "the worktree",
        )
        .await;
        edit(&env, "source", &source, |data| {
            data["path"] = json!("/moved")
        })
        .await;
        drop(paths);
    };
    let (late, ()) = tokio::join!(late, moved);
    assert_eq!(
        late["detail"],
        "The repository path changed during session creation"
    );
    edit(&env, "source", &source, |data| {
        data["path"] = json!(repo.path());
    })
    .await;
    // An agent that may not lead work on a repository is refused before git makes anything.
    let body = ask("branch", json!({"lead_agent_id": tess}));
    let (status, ..) = env.call_raw(Method::POST, &list, Some(body), &[]).await;
    assert!((400..500).contains(&status), "{status}");
    edit(&env, "space", &space, |data| {
        data["lead_agent_id"] = Value::Null
    })
    .await;
    let nobody = env
        .call(Method::POST, &list, Some(json!({"mode": "none"})), 422)
        .await;
    assert_eq!(
        (&nobody["code"], &nobody["detail"]),
        (&json!("outside_space"), &json!("Pick a lead agent"))
    );
    assert_eq!(items(&env, &list).await.len(), before);
    assert_eq!(run_git(&["branch", "--format=%(refname:short)"]), "main\n");
    assert_eq!(run_git(&["worktree", "list"]).lines().count(), 1);
}

#[tokio::test]
async fn runs_are_filtered_and_old_records_still_read() {
    let env = server().await;
    let run = |id: &str, at: &str, extra: Value| {
        let mut run = json!({"id": id, "space_id": "spc_a", "agent_id": "agt_a", "state": "ended", "created_at": at});
        for (key, value) in extra.as_object().unwrap() {
            run[key] = value.clone();
        }
        run
    };
    let wake = json!({"reason": "assigned", "from": "agt_b"});
    for data in [
        run(
            "run_1",
            "2026-12-01T00:00:00.000Z",
            json!({"issue_id": "iss_1", "chat_id": "iss_1", "chat_kind": "issue", "wake": wake}),
        ),
        run(
            "run_2",
            "2026-12-02T00:00:00.000Z",
            json!({"session_id": "ses_1", "chat_id": "ses_1", "chat_kind": "session", "agent_id": "agt_b"}),
        ),
        // Written by an older version: another name for the time, and usage as the engine sent it.
        json!({"id": "run_3", "space_id": "spc_b", "agent_id": "agt_a", "chat_id": "agt_a", "chat_kind": "agent_chat",
            "started_at": "2026-12-03T00:00:00.000Z",
            "usage": {"inputTokens": 3, "outputTokens": 4}}),
        // Goal issue run that shares originating session_id (must be excluded by chat_kind=session).
        run(
            "run_4",
            "2026-12-04T00:00:00.000Z",
            json!({"session_id": "ses_1", "issue_id": "iss_2", "chat_id": "iss_2", "chat_kind": "issue", "agent_id": "agt_b"}),
        ),
        // Legacy session run without chat_kind (must still match chat_kind=session).
        run(
            "run_5",
            "2026-12-05T00:00:00.000Z",
            json!({"session_id": "ses_1", "agent_id": "agt_b"}),
        ),
    ] {
        seed(&env, "run", "x", data).await;
    }
    let ids = async |query: &str| {
        items(&env, &format!("/runs?{query}"))
            .await
            .iter()
            .map(|run| run["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for (query, want) in [
        ("", vec!["run_5", "run_4", "run_3", "run_2", "run_1"]),
        ("limit=1", vec!["run_5"]),
        ("space_id=spc_a", vec!["run_5", "run_4", "run_2", "run_1"]),
        ("agent_id=agt_a", vec!["run_3", "run_1"]),
        ("issue_id=iss_1", vec!["run_1"]),
        ("session_id=ses_1", vec!["run_5", "run_4", "run_2"]),
        ("session_id=ses_1&chat_kind=session", vec!["run_5", "run_2"]),
        ("session_id=ses_1&chat_kind=issue", vec!["run_4"]),
        ("chat_id=agt_a&chat_kind=agent_chat", vec!["run_3"]),
        ("chat_kind=session", vec!["run_5", "run_2"]),
        (
            "from=2026-12-02T00:00:00Z",
            vec!["run_5", "run_4", "run_3", "run_2"],
        ),
        ("until=2026-12-02T07:00:00%2B07:00", vec!["run_1"]),
    ] {
        assert_eq!(ids(query).await, want, "{query}");
    }
    let bad = env.call(Method::GET, "/runs?from=soon", None, 400).await;
    assert_eq!(bad["detail"], "from must be an RFC3339 timestamp");

    let old = env.call(Method::GET, "/runs/run_3", None, 200).await;
    assert_eq!(old["created_at"], "2026-12-03T00:00:00.000Z");
    assert_eq!(
        old["usage"],
        json!({"input_tokens": 3, "output_tokens": 4, "total_tokens": 7, "cached_tokens": null})
    );
    assert_eq!(
        [&old["context_used"], &old["context_size"]],
        [&Value::Null, &Value::Null]
    );
    let first = env.call(Method::GET, "/runs/run_1", None, 200).await;
    assert_eq!(first["wake"], wake);
    env.call(Method::GET, "/runs/run_x", None, 404).await;
}

#[tokio::test]
async fn a_chosen_model_effort_or_access_is_saved_and_announced() {
    let env = server().await;
    let (_, kai, _, id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    unsafe {
        std::env::set_var(
            "LEGOS_FAKE_MODELS_FAKEENGINE",
            r#"[{"id":"small","name":"Small"},{"id":"large","name":"Large"}]"#,
        );
    }
    let path = format!("/sessions/{id}/model");
    let post = async |body: Value| {
        let (status, answer, _) = env.call_raw(Method::POST, &path, Some(body), &[]).await;
        (status, answer)
    };
    let effort = post(json!({"effort_id": "high"})).await;
    let alone = stored(&env, "session", &id).await;
    let model = post(json!({"model_id": "large"})).await;
    let both = stored(&env, "session", &id).await;
    let unknown = post(json!({"model_id": "huge"})).await;
    let empty = post(json!({})).await;
    let slot = {
        let agent = stored(&env, "agent", &kai).await;
        let chat = Chat {
            kind: Kind::Session,
            data: both.clone(),
        };
        let engine = env.daemon.engine("eng_fake").unwrap();
        env.daemon.turns.reserve(&chat, &agent, engine).unwrap()
    };
    let busy = post(json!({"model_id": "small"})).await;
    drop(slot);
    unsafe {
        std::env::remove_var("LEGOS_FAKE_MODELS_FAKEENGINE");
    }

    let of = |value: &str| json!({"id": value, "engine_id": "eng_fake", "agent_id": kai});
    assert_eq!(effort.0, 200, "{}", effort.1);
    assert_eq!(alone["effort"], of("high"));
    assert!(alone["model"].is_null(), "an effort does not pin a model");
    assert_eq!(model.0, 200, "{}", model.1);
    assert_eq!(model.1["current_model_id"], "large");
    let mut large = of("large");
    large["effort_id"] = json!("high");
    assert_eq!(both["model"], large);
    assert!(both.get("effort").is_none(), "it moved into the model");
    assert_eq!(
        (unknown.0, &unknown.1["detail"]),
        (400, &json!("Choose a model advertised by the engine"))
    );
    assert_eq!(
        (empty.0, &empty.1["detail"]),
        (400, &json!("model_id must contain 1–256 characters"))
    );
    assert_eq!(
        (busy.0, &busy.1["detail"]),
        (409, &json!("A turn is already running in this chat"))
    );
    let topic = format!("session:{id}");
    let told = events(&env, "chat.model_changed").await;
    assert_eq!(told.len(), 2);
    assert_eq!(
        told[1],
        (topic.clone(), "chat.model_changed".into(), model.1)
    );

    let access = format!("/sessions/{id}/access");
    let answer = env
        .call(
            Method::POST,
            &access,
            Some(json!({"level": "full-access"})),
            200,
        )
        .await;
    for (body, detail) in [
        (json!({}), "level is required"),
        (
            json!({"level": "root"}),
            "level must be plan, accept-edits or full-access",
        ),
    ] {
        let bad = env.call(Method::POST, &access, Some(body), 400).await;
        assert_eq!(bad["detail"], detail);
    }
    let told = events(&env, "chat.access_changed").await;
    assert_eq!(told, [(topic, "chat.access_changed".into(), answer)]);
}

#[tokio::test]
async fn a_refused_side_question_says_why() {
    let env = server().await;
    let (_, _, _, id) = setup_proposal_session(&env).await;
    let ask = |key: &str, value: Value| {
        let mut body = json!({"question": "why?"});
        body[key] = value;
        body
    };
    let turn = |role: &str, text: &str| json!([{"role": role, "text": text}]);
    let long = "a".repeat(4001);
    for (body, detail) in [
        (json!({}), "question must be a non-empty string"),
        (
            ask("question", json!(long)),
            "question exceeds 4,000 characters",
        ),
        (ask("quote", json!(1)), "quote must be a string"),
        (ask("quote", json!(long)), "quote exceeds 4,000 characters"),
        (ask("message_id", json!(1)), "message_id must be a string"),
        (
            ask("message_id", json!("m".repeat(129))),
            "message_id exceeds 128 characters",
        ),
        (ask("history", json!(1)), "history must be an array"),
        (
            ask("history", json!(vec![1; 9])),
            "history can include at most 8 turns",
        ),
        (
            ask("history", json!([1])),
            "Each history item must be an object",
        ),
        (
            ask("history", turn("system", "x")),
            "history role must be 'user' or 'assistant'",
        ),
        (
            ask("history", turn("user", " ")),
            "history text must be a non-empty string",
        ),
        (
            ask("history", turn("user", &long)),
            "history text exceeds 4,000 characters",
        ),
    ] {
        let answer = env
            .call(
                Method::POST,
                &format!("/sessions/{id}/side-question"),
                Some(body),
                400,
            )
            .await;
        assert_eq!(answer["detail"], detail);
    }
}

#[tokio::test]
async fn a_file_without_content_is_attached() {
    let env = server().await;
    let (_, _, _, id) = setup_proposal_session(&env).await;
    let path = format!("/sessions/{id}/messages");
    let (status, answer) = send(&env, &path, attach("file", vec![file("a", "")])).await;
    assert_eq!(status, 202, "{answer}");
}

/// Each line is the prompt of one turn.
fn prompts(dir: &tempfile::TempDir) -> Vec<String> {
    let path = dir.path().join("prompts.log");
    let log = fs::read_to_string(path).unwrap_or_default();
    log.lines().map(str::to_owned).collect()
}

fn log_prompts() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", dir.path().join("prompts.log"));
    }
    dir
}

fn kinds(message: &Value) -> Vec<&str> {
    let parts = message["parts"].as_array().unwrap().iter();
    parts.map(|part| part["type"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn what_was_quoted_is_stored_with_the_message_and_told_to_an_agent_once() {
    let env = server().await;
    let (space, kai, tess, _) = setup_proposal_session(&env).await;
    let id = session(&env, &space, &kai, "").await;
    let path = format!("/sessions/{id}/messages");
    let _script = set_fake_script(json!({
        "Kai": [[{"text": "Seen."}]],
        "Tess": [[{"text": "Told."}]],
    }));
    let log = log_prompts();
    probe_proposal_engines(&env).await;

    // A quote alone is no message, as before.
    let (status, _) = send(&env, &path, json!({"quotes": [{"text": "alone"}]})).await;
    assert_eq!(status, 400);

    let body = json!({
        "text": "What about these?",
        "quotes": [{"message_id": "msg_1", "text": "quote-one\nsecond line"}, {"text": "quote-two"},
                   {"text": "quote-three"}, {"text": "quote-four"}],
        "attachments": [{"name": "a.txt", "kind": "file", "files": [{"path": "a.txt", "data": "aGk="}]}],
    });
    let sent = send_session_body(&env, &id, "q-once", body.clone()).await;
    let message = &sent["message"];
    assert_eq!(
        kinds(message),
        ["quote", "quote", "quote", "quote", "text", "attachment"]
    );
    assert_eq!(message["parts"][0]["text"], "quote-one\nsecond line");
    assert_eq!(message["parts"][0]["message_id"], "msg_1");
    assert_eq!(message["parts"][1].get("message_id"), None);

    // The same key again: the same answer, stored once.
    assert_eq!(send_session_body(&env, &id, "q-once", body).await, sent);
    wait_for_session_text(&env, &id, "Seen.").await;
    wait_for(
        || async { env.daemon.turns.status(&kai) == "idle" },
        "kai idle",
    )
    .await;
    let stored = items(&env, &path).await;
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0]["parts"], message["parts"]);

    // The title and the line in the list are the words, not what was quoted.
    let listed = items(&env, &format!("/spaces/{space}/sessions")).await;
    let row = listed.iter().find(|row| row["id"] == id.as_str()).unwrap();
    assert_eq!(row["title"], "What about these?");
    env.call(
        Method::PATCH,
        &format!("/sessions/{id}"),
        Some(json!({"lead_agent_id": tess})),
        200,
    )
    .await;

    // A fork keeps them.
    let fork = env
        .call(
            Method::POST,
            &format!("/sessions/{id}/fork"),
            Some(json!({"message_id": message["id"]})),
            201,
        )
        .await;
    let fork = fork["id"].as_str().unwrap();
    let forked = items(&env, &format!("/sessions/{fork}/messages")).await;
    assert_eq!(forked[0]["parts"], message["parts"]);
    let file = format!(
        "{}/messages/{}/files/0",
        env.base,
        forked[0]["id"].as_str().unwrap()
    );
    let read = env.client.get(file).bearer_auth(&env.token).send().await;
    let read = read.unwrap();
    assert_eq!(read.status(), 200);
    assert_eq!(read.text().await.unwrap(), "hi");

    // Another agent is told the history, with each quote once.
    send_session_msg(&env, &id, "q-tess", "And now?").await;
    wait_for_session_text(&env, &id, "Told.").await;
    let prompts = prompts(&log);
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    for prompt in &prompts {
        for quote in ["quote-one", "quote-two", "quote-three", "quote-four"] {
            assert_eq!(prompt.matches(quote).count(), 1, "{quote} in {prompt}");
        }
    }
}

#[tokio::test]
async fn a_queued_message_keeps_its_quote_and_the_line_of_the_list_shows_words() {
    let env = server().await;
    let (space, kai, _, id) = setup_proposal_session(&env).await;
    let gate = tempfile::tempdir().unwrap();
    let go = gate.path().join("go");
    let _script = set_fake_script(json!({
        "Kai": [[{"wait_for": go}, {"text": "First."}], [{"text": "Second."}]],
    }));
    let log = log_prompts();
    probe_proposal_engines(&env).await;
    send_session_msg(&env, &id, "qq-1", "start").await;
    wait_for(|| async { env.daemon.turns.busy(&id) }, "busy").await;

    let queued = send_session_body(
        &env,
        &id,
        "qq-2",
        json!({"text": "later", "delivery": "queue", "quotes": [{"text": "held-quote"}]}),
    )
    .await;
    assert_eq!(queued["message"]["state"], "queued");
    assert_eq!(kinds(&queued["message"]), ["quote", "text"]);
    let listed = items(&env, &format!("/spaces/{space}/sessions")).await;
    let row = listed.iter().find(|row| row["id"] == id.as_str()).unwrap();
    assert_eq!(row["snippet"], "later", "{row}");

    fs::write(&go, "").unwrap();
    wait_for_session_text(&env, &id, "Second.").await;
    wait_for(
        || async { env.daemon.turns.status(&kai) == "idle" },
        "kai idle",
    )
    .await;
    let prompts = prompts(&log);
    assert_eq!(prompts.len(), 2);
    assert_eq!(
        prompts[1].matches("held-quote").count(),
        1,
        "{}",
        prompts[1]
    );
    let read = items(&env, &format!("/sessions/{id}/messages")).await;
    let read = read
        .iter()
        .find(|message| message["id"] == queued["message"]["id"])
        .unwrap();
    assert_eq!(read["state"], "completed");
    assert_eq!(kinds(read), ["quote", "text"]);
}

#[tokio::test]
async fn a_quote_carried_into_a_steered_turn_is_not_told_twice_by_the_history() {
    let env = server().await;
    let (_, kai, _, id) = setup_proposal_session(&env).await;
    let gate = tempfile::tempdir().unwrap();
    let never = gate.path().join("never");
    // Stopping ends the engine, so the next one is new, hears the history and starts over.
    let _script = set_fake_script(json!({"Kai": [[{"wait_for": never}, {"text": "Late."}]]}));
    let log = log_prompts();
    probe_proposal_engines(&env).await;
    send_session_msg(&env, &id, "qs-1", "start").await;
    wait_for(|| async { prompts(&log).len() == 1 }, "first turn").await;
    let body = json!({"text": "waits", "delivery": "queue", "quotes": [{"text": "carried-quote"}]});
    send_session_body(&env, &id, "qs-2", body).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "Steered."}]]}));
    let body = json!({"text": "now", "delivery": "interrupt"});
    send_session_body(&env, &id, "qs-3", body).await;
    wait_for_session_text(&env, &id, "Steered.").await;
    wait_for(
        || async { env.daemon.turns.status(&kai) == "idle" },
        "kai idle",
    )
    .await;
    let prompts = prompts(&log);
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(
        prompts[1].contains("user: start"),
        "a new engine is told the history"
    );
    assert_eq!(
        prompts[1].matches("carried-quote").count(),
        1,
        "{}",
        prompts[1]
    );
}
