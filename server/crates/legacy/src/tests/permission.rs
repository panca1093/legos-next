//! Questions of an agent before it does something, and the commands a person allowed for good.

use super::chat::{edit, items, seed, send};
use super::*;
use crate::chat::{Chat, Kind};

const OPTIONS: [(&str, &str); 2] = [("yes", "allow_once"), ("no", "reject_once")];

fn asks(command: &str) -> Value {
    let options: Vec<Value> = OPTIONS
        .iter()
        .map(|(id, kind)| json!({"optionId": id, "kind": kind}))
        .collect();
    json!({"toolCall": {"kind": "execute", "title": "run", "rawInput": {"command": command}}, "options": options})
}

async fn record(env: &Env, kind: &str, id: &str) -> Value {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::get(&mut db, kind, id).await.unwrap().0
        })
        .await
}

async fn pending(env: &Env) -> Value {
    wait_for(
        || async { !items(env, "/permissions").await.is_empty() },
        "a question",
    )
    .await;
    items(env, "/permissions").await.remove(0)
}

/// What the engine is told when `answer` is given to its question, and the question if there was one.
async fn ask(
    env: &Env,
    chat: &Chat,
    agent: &Value,
    command: &str,
    answer: Value,
) -> (Value, Option<Value>) {
    let daemon = env.daemon.clone();
    let engine = daemon.engine("eng_fake").unwrap().clone();
    let params = asks(command);
    let before = items(env, "/permissions?state=all").await.len();
    let told = env
        .app
        .scope(async || {
            let request = crate::permission::request(&daemon, chat, agent, &engine, &params);
            let person = async {
                let question = pending(env).await;
                let path = format!("/permissions/{}/answer", question["id"].as_str().unwrap());
                env.call(Method::POST, &path, Some(answer), 200).await;
                std::future::pending::<()>().await;
            };
            tokio::select! {
                told = request => told.unwrap(),
                _ = person => unreachable!(),
            }
        })
        .await;
    let mut asked = items(env, "/permissions?state=all").await;
    (told, asked.drain(before..).next())
}

#[tokio::test]
async fn a_question_is_shown_told_and_answered_once() {
    let env = server().await;
    let agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name": "Ask", "role": "B", "engine_id": "eng_askmode"})),
            201,
        )
        .await;
    let agent_id = agent["id"].as_str().unwrap();
    let _script = set_fake_script(json!({"Ask": [[
        {"permission": {"kind": "edit", "title": "Change a file"}}, {"sleep_ms": 700}, {"text": "changed"}
    ]]}));
    let path = format!("/agents/{agent_id}/chat/messages");
    let (status, answer) = send(&env, &path, json!({"text": "go"})).await;
    assert_eq!(status, 202, "{answer}");
    let question = pending(&env).await;
    let id = question["id"].as_str().unwrap();
    let chat = env
        .call(Method::GET, &format!("/agents/{agent_id}/chat"), None, 200)
        .await;
    let expires = chrono::DateTime::parse_from_rfc3339(question["expires_at"].as_str().unwrap());
    let requested =
        chrono::DateTime::parse_from_rfc3339(question["requested_at"].as_str().unwrap());
    let lasts = (expires.unwrap() - requested.unwrap()).num_seconds();
    assert!((299..=301).contains(&lasts), "{lasts}");
    let mut fixed = question.clone();
    for changing in ["requested_at", "expires_at"] {
        fixed.as_object_mut().unwrap().remove(changing);
    }
    assert_eq!(
        fixed,
        json!({"id": id, "session_id": chat["id"], "agent_id": agent_id,
            "tool_call": {"toolCallId": "perm-1", "kind": "edit", "title": "Change a file"},
            "options": [{"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "no", "name": "Reject", "kind": "reject_once"}],
            "can_remember": false, "state": "pending", "outcome": null, "answered_by": null, "selected_option_id": null})
    );
    let own = format!("session:{}", chat["id"].as_str().unwrap());
    let told = events(&env, "permission.requested").await;
    let same = |topic: &str| {
        (
            topic.to_owned(),
            "permission.requested".to_owned(),
            question.clone(),
        )
    };
    assert_eq!(told, [same("needs"), same(&own)]);
    let card = items(&env, &path).await.pop().unwrap();
    assert_eq!(card["author"], json!({"kind": "system"}));
    assert_eq!(
        card["parts"],
        json!([{"type": "card", "card": "permission", "ref": id}])
    );

    let answer = format!("/permissions/{id}/answer");
    for (body, detail) in [
        (json!({}), "option_id must contain 1–256 characters"),
        (json!({"option_id": "maybe"}), "Unknown permission option"),
        (
            json!({"option_id": "yes", "remember": true}),
            "This permission cannot be remembered",
        ),
    ] {
        let bad = env.call(Method::POST, &answer, Some(body), 400).await;
        assert_eq!(bad["detail"], detail);
    }
    let yes = Some(json!({"option_id": "yes"}));
    let done = env.call(Method::POST, &answer, yes.clone(), 200).await;
    let device = done["answered_by"].as_str().unwrap();
    assert!(device.starts_with("dev_"), "{done}");
    assert_eq!(
        [
            &done["state"],
            &done["outcome"],
            &done["selected_option_id"]
        ],
        ["resolved", "selected", "yes"]
    );
    wait_for(
        || async { env.daemon.turns.status(agent_id) == "working" },
        "the agent working again",
    )
    .await;
    let again = env.call(Method::POST, &answer, yes, 409).await;
    assert_eq!(
        [&again["code"], &again["detail"]],
        ["already_answered", "Permission was already answered"]
    );
    let resolved =
        json!({"permission_id": id, "outcome": "selected", "option_id": "yes", "by": device});
    let told = events(&env, "permission.resolved").await;
    let same = |topic: &str| {
        (
            topic.to_owned(),
            "permission.resolved".to_owned(),
            resolved.clone(),
        )
    };
    assert_eq!(told, [same("needs"), same(&own)]);

    wait_for(
        || async { env.daemon.turns.status(agent_id) == "idle" },
        "the end of the turn",
    )
    .await;
    let reply = &items(&env, &path).await[1];
    assert_eq!(reply["parts"][0]["text"], "changed");
    let run = items(&env, "/runs").await.remove(0);
    assert!(run["permission_wait_ms"].as_u64().unwrap() > 0);

    seed(
        &env,
        "permission",
        "x",
        json!({"id": "prm_open", "state": "pending", "rule": {"fingerprint": "f"}}),
    )
    .await;
    for (query, want) in [
        ("", 1),
        ("?state=pending", 1),
        ("?state=resolved", 1),
        ("?state=all", 2),
    ] {
        let rows = items(&env, &format!("/permissions{query}")).await;
        assert_eq!(rows.len(), want, "{query}");
        assert!(rows.iter().all(|row| row.get("rule").is_none()));
    }
    let bad = env
        .call(Method::GET, "/permissions?state=old", None, 400)
        .await;
    assert_eq!(bad["detail"], "Unknown permission state");
    env.call(
        Method::POST,
        "/permissions/prm_none/answer",
        Some(json!({"option_id": "yes"})),
        404,
    )
    .await;
}

#[tokio::test]
async fn a_remembered_command_is_not_asked_again_until_it_is_revoked() {
    let env = server().await;
    let (_, kai, tess, id) = setup_proposal_session(&env).await;
    let chat = Chat {
        kind: Kind::Session,
        data: record(&env, "session", &id).await,
    };
    let (kai, tess) = (
        record(&env, "agent", &kai).await,
        record(&env, "agent", &tess).await,
    );
    let yes = json!({"option_id": "yes"});
    let always = json!({"option_id": "yes", "remember": true});
    let no = json!({"option_id": "no"});
    let picked = |id: &str| json!({"outcome": {"outcome": "selected", "optionId": id}});

    let (told, question) = ask(&env, &chat, &kai, "make test", always).await;
    assert_eq!(told, picked("yes"));
    assert_eq!(question.unwrap()["can_remember"], true);
    let rules = items(&env, "/permission-rules").await;
    assert_eq!(rules.len(), 1);
    let rule = rules[0]["id"].as_str().unwrap();
    assert!(rules[0].get("fingerprint").is_none());
    assert_eq!(
        [
            &rules[0]["pattern"],
            &rules[0]["agent_id"],
            &rules[0]["tool_kind"],
            &rules[0]["engine_id"],
            &rules[0]["space_id"]
        ],
        [
            &json!("make test"),
            &kai["id"],
            &json!("execute"),
            &json!("eng_fake"),
            &chat.data["space_id"]
        ]
    );

    assert_eq!(
        ask(&env, &chat, &kai, "make test", no.clone()).await,
        (picked("yes"), None),
        "allowed without a question"
    );
    for (agent, command) in [(&tess, "make test"), (&kai, "make test2")] {
        let (told, question) = ask(&env, &chat, agent, command, no.clone()).await;
        assert_eq!(told, picked("no"));
        assert!(question.is_some(), "{command}");
    }
    // Sending work away is asked every time.
    for command in ["git push", "gh pr merge 1"] {
        let (_, question) = ask(&env, &chat, &kai, command, yes.clone()).await;
        assert_eq!(question.unwrap()["can_remember"], false, "{command}");
    }

    let path = format!("/permission-rules/{rule}");
    let (status, ..) = env.call_raw(Method::DELETE, &path, None, &[]).await;
    assert_eq!(status, 204);
    env.call(Method::DELETE, &path, None, 404).await;
    let (told, question) = ask(&env, &chat, &kai, "make test", no).await;
    assert_eq!(told, picked("no"));
    assert!(question.is_some());
}

#[tokio::test]
async fn a_question_nobody_answers_is_refused_after_five_minutes() {
    let env = server().await;
    let (_, kai, _, id) = setup_proposal_session(&env).await;
    let chat = Chat {
        kind: Kind::Session,
        data: record(&env, "session", &id).await,
    };
    let agent = record(&env, "agent", &kai).await;
    let daemon = env.daemon.clone();
    let engine = daemon.engine("eng_fake").unwrap().clone();
    let params = asks("make");
    let told = env
        .app
        .scope(async || {
            let request = crate::permission::request(&daemon, &chat, &agent, &engine, &params);
            let clock = async {
                pending(&env).await;
                let pass = async |seconds: u64| {
                    tokio::time::pause();
                    tokio::time::advance(Duration::from_secs(seconds)).await;
                    tokio::time::resume();
                };
                pass(240).await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                assert_eq!(
                    items(&env, "/permissions").await.len(),
                    1,
                    "after 4 minutes"
                );
                pass(60).await;
            };
            tokio::join!(request, clock).0.unwrap()
        })
        .await;
    assert_eq!(
        told,
        json!({"outcome": {"outcome": "selected", "optionId": "no"}})
    );
    let done = items(&env, "/permissions?state=resolved").await;
    assert_eq!(
        [
            &done[0]["outcome"],
            &done[0]["selected_option_id"],
            &done[0]["answered_by"]
        ],
        [&json!("timed_out"), &json!("no"), &Value::Null]
    );
    assert_eq!(events(&env, "permission.resolved").await.len(), 2);
}

#[tokio::test]
async fn a_typed_yes_or_no_answers_the_only_open_question() {
    let env = server().await;
    let (_, _, _, id) = setup_proposal_session(&env).await;
    let path = format!("/sessions/{id}/messages");
    let question = |id: &str| {
        let mut data = asks("make");
        data["id"] = json!(id);
        data["state"] = json!("pending");
        data
    };
    let typed = async |text: &str| {
        let chat = Chat {
            kind: Kind::Session,
            data: json!({"id": id}),
        };
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                crate::permission::answer_text(&mut db, "dev_x", &chat, text)
                    .await
                    .unwrap()
            })
            .await
    };
    assert_eq!(typed("yes").await, None, "nothing is open");
    for (n, (text, want)) in [
        ("yes", "yes"),
        (" Run them! ", "yes"),
        ("Yes, run them.", "yes"),
        ("allow once", "yes"),
        ("No.", "no"),
        ("reject", "no"),
        ("DENY", "no"),
    ]
    .into_iter()
    .enumerate()
    {
        let prm = format!("prm_{n}");
        seed(&env, "permission", &id, question(&prm)).await;
        for other in ["sure", "yes please", ""] {
            assert_eq!(typed(other).await, None, "{other}");
        }
        assert_eq!(typed(text).await, Some(prm.clone()), "{text}");
        let done = record(&env, "permission", &prm).await;
        assert_eq!(
            [
                &done["outcome"],
                &done["selected_option_id"],
                &done["answered_by"]
            ],
            ["selected", want, "dev_x"]
        );
    }

    seed(&env, "permission", &id, question("prm_a")).await;
    let (status, sent) = send(&env, &path, json!({"text": "yes"})).await;
    assert_eq!(
        (status, &sent["answered_card"], &sent["routed_to"]),
        (202, &json!("prm_a"), &json!([]))
    );
    for prm in ["prm_b", "prm_c"] {
        seed(&env, "permission", &id, question(prm)).await;
    }
    assert_eq!(typed("yes").await, None, "it is not clear which one");
    edit(&env, "permission", "prm_b", |data| {
        data["state"] = json!("resolved")
    })
    .await;
    assert_eq!(typed("yes").await, Some("prm_c".into()));
}
