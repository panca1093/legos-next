//! Locks the whole tree of a space, and what testing an engine answers and stores.

use super::spaces::{agent, get, put, refused, space, stored};
use super::turn_start::NoProgram;
use super::*;

async fn probe(env: &Env, engine: &str) -> Value {
    let key = acp::probe_key(env.daemon.engine(engine).unwrap());
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let found: String =
                sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
                    .bind(key)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap();
            serde_json::from_str(&found).unwrap()
        })
        .await
}

async fn say(env: &Env, session: &str, message: Value) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("INSERT INTO messages(id,chat_id,data) VALUES (?,?,?)")
                .bind(message["id"].as_str())
                .bind(session)
                .bind(message.to_string())
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
}

#[tokio::test]
async fn the_tree_shows_everything_of_its_space_in_order_of_id() {
    let env = server().await;
    let id = space(&env, "Mine", json!([])).await;
    let other = space(&env, "Other", json!([])).await;
    let here = env.data.to_str().unwrap();

    let source = |id: &str, kind: &str| json!({"id":id,"name":id,"kind":kind,"from_later":1});
    for (parent, id, kind) in [
        (&id, "src_4", "folder"),
        (&id, "src_3", "repo"),
        (&id, "src_2", "link"),
        (&id, "src_1", "repo"),
        (&other, "src_0", "repo"),
    ] {
        put(&env, "source", parent, source(id, kind)).await;
    }
    let tree = |id: &str, path: &str, external: bool| json!({"id":id,"path":path,"external":external,"state":"active"});
    let (kept, unmounted) = (
        tree("wt_1", here, false),
        tree("wt_2", "/nowhere/ext", true),
    );
    for (source, tree) in [
        ("src_1", tree("wt_3", "/nowhere/gone", false)),
        ("src_1", unmounted.clone()),
        ("src_1", kept.clone()),
        ("src_0", tree("wt_0", here, false)),
    ] {
        put(&env, "worktree", source, tree).await;
    }
    let session = |id: &str, tree: Value| json!({"id":id,"title":id,"worktree_id":tree});
    for (parent, id, tree) in [
        (&id, "ses_6", json!("wt_0")),
        (&id, "ses_5", json!("wt_3")),
        (&id, "ses_4", Value::Null),
        (&id, "ses_3", json!("wt_2")),
        (&id, "ses_2", json!("wt_1")),
        (&id, "ses_1", json!("wt_1")),
        (&other, "ses_0", json!("wt_1")),
    ] {
        put(&env, "session", parent, session(id, tree)).await;
    }

    let long = "é".repeat(241);
    for (id, text, withdrawn) in [
        ("msg_1", "first", false),
        ("msg_2", &long, false),
        ("msg_3", "taken back", true),
    ] {
        let message = json!({"id":id,"created_at":format!("at {id}"),"withdrawn":withdrawn,
            "parts":[{"type":"text","text":text}]});
        say(&env, "ses_1", message).await;
    }
    for (id, state) in [("prm_1", "pending"), ("prm_2", "allowed")] {
        put(
            &env,
            "permission",
            "ses_1",
            json!({"id":id,"state":state,"created_at":store::now()}),
        )
        .await;
    }
    for (id, space, cost) in [("run_1", &id, 1.5), ("run_2", &other, 4.0)] {
        let run = json!({"id":id,"space_id":space,"agent_id":"agt_x","engine":"eng_fake","state":"ended",
            "cost":cost,"usage":null,"created_at":store::now()});
        put(&env, "run", space, run).await;
    }
    let lead = agent(&env, "Lead", json!({})).await;
    let lead = stored(&env, "agent", &lead).await;
    let chat = crate::chat::Chat {
        kind: crate::chat::Kind::Session,
        data: stored(&env, "session", "ses_4").await,
    };
    let engine = env.daemon.engine("eng_fake").unwrap();
    let _busy = env.daemon.turns.reserve(&chat, &lead, engine).unwrap();

    let shown = |id: &str, tree: Value, more: Value| {
        let mut row = session(id, tree);
        let computed = json!({"session_id":id,"messages":0,"snippet":null,"last_message_at":null,
            "needs":0,"busy":false,"in_history":false});
        for fields in [computed, more] {
            for (key, value) in fields.as_object().unwrap() {
                row[key] = value.clone();
            }
        }
        row
    };
    let with = |mut tree: Value, sessions: Value| {
        tree["sessions"] = sessions;
        tree
    };
    let told =
        json!({"messages":2,"snippet":"é".repeat(240),"last_message_at":"at msg_2","needs":1});
    let mut mine = stored(&env, "space", &id).await;
    mine["spend"] = get(&env, &format!("/spaces/{id}")).await["spend"].clone();
    assert_eq!(mine["spend"]["today"]["cost"], 1.5);
    assert_eq!(
        get(&env, &format!("/spaces/{id}/tree")).await,
        json!({
            "space": mine,
            "repos": [
                {"source": source("src_1", "repo"), "worktrees": [
                    with(kept, json!([
                        shown("ses_1", json!("wt_1"), told),
                        shown("ses_2", json!("wt_1"), json!({})),
                    ])),
                    // The folder of an external worktree may be on a disk that is away.
                    with(unmounted, json!([shown("ses_3", json!("wt_2"), json!({}))])),
                ]},
                {"source": source("src_3", "repo"), "worktrees": []},
            ],
            "other_sources": [source("src_2", "link"), source("src_4", "folder")],
            "loose_sessions": [
                shown("ses_4", Value::Null, json!({"busy":true})),
                shown("ses_5", json!("wt_3"), json!({"in_history":true})),
                shown("ses_6", json!("wt_0"), json!({})),
            ],
        })
    );
    let unknown = super::spaces::send(&env, Method::GET, "/spaces/spc_none/tree", None).await;
    refused(unknown, 404, "not_found", "Resource not found", "unknown");
}

#[tokio::test]
async fn testing_an_engine_stores_what_it_found_before_it_answers() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "Hello"}]]}));
    let mut skills = vec![];
    for name in ["Notes", "Deploy"] {
        let dir = write_skill_dir(name, "n", &[]);
        let body = json!({"path":dir.path()});
        let made = env
            .call(Method::POST, "/skills/import", Some(body), 201)
            .await;
        skills.push(made);
    }
    let kai = env.new_skill_agent(&["notes", "deploy"]).await;
    unsafe {
        std::env::set_var("LEGOS_FAKE_COMMANDS", "/notes");
    }
    let test = async |engine: &str, body: Value| {
        let path = format!("/engines/{engine}/test");
        super::spaces::send(&env, Method::POST, &path, Some(body)).await
    };

    let (status, mut answer) = test("eng_fake", json!({"agent_id":kai})).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(
        answer["skills"],
        json!([
            {"slug":"notes","hash":skills[0]["hash"],"delivered":true,"listed":true},
            {"slug":"deploy","hash":skills[1]["hash"],"delivered":true,"listed":false},
        ])
    );
    assert_eq!(answer["available_commands"], json!(["/notes"]));
    assert_eq!(answer["welcome_started"], true);
    answer["welcome_started"] = json!(false);
    assert_eq!(probe(&env, "eng_fake").await, answer);
    wait_for(
        || async { env.daemon.turns.status(&kai) == "idle" },
        "the hello",
    )
    .await;

    // Nothing is tried, so what was found before stays.
    let unknown = test("eng_fake", json!({"agent_id":"agt_none"})).await;
    refused(unknown, 404, "not_found", "Resource not found", "unknown");
    assert_eq!(probe(&env, "eng_fake").await, answer);

    let old = agent(&env, "Old", json!({})).await;
    super::chat::edit(&env, "agent", &old, |agent| agent["archived"] = json!(true)).await;
    let (status, archived) = test("eng_fake", json!({"agent_id":old})).await;
    assert_eq!(status, 200, "{archived}");
    assert_eq!(archived["welcome_started"], true);
    wait_for(
        || async { env.daemon.turns.status(&old) == "idle" },
        "the hello of an archived agent",
    )
    .await;

    let signed_out = "Authentication required: Authentication required";
    let refusal = test("eng_gemini", json!({})).await;
    refused(refusal, 502, "auth_required", signed_out, "signed out");
    let failed = |detail: &str| json!({"ok":false,"detail":detail});
    assert_eq!(probe(&env, "eng_gemini").await, failed(signed_out));

    let _gone = NoProgram::new(&env);
    let missing = "could not start Fake";
    let refusal = test("eng_fake", json!({"agent_id":kai})).await;
    refused(refusal, 502, "engine_error", missing, "no program");
    assert_eq!(probe(&env, "eng_fake").await, failed(missing));
}
