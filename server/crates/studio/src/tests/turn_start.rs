//! What has to hold before an engine is asked, and what it is told.

use super::chat::{edit, items, seed, send, session};
use super::goals::{attach, repo};
use super::spaces::{agent, get, refused};
use super::*;

const NO_READ_ONLY: (u16, &str, &str) = (
    422,
    "engine_unsupported",
    "The engine cannot enforce read-only mode",
);
const NO_PROGRAM: (u16, &str, &str) = (502, "engine_error", "Engine executable is missing");

/// Takes the program of the test engines away until it is dropped.
pub(super) struct NoProgram(PathBuf, PathBuf);

impl NoProgram {
    pub(super) fn new(env: &Env) -> Self {
        let program = env.data.join("fake-acp-wrap.py");
        let away = env.data.join("fake-acp-wrap.away");
        fs::rename(&program, &away).unwrap();
        Self(program, away)
    }
}

impl Drop for NoProgram {
    fn drop(&mut self) {
        fs::rename(&self.1, &self.0).unwrap();
    }
}

pub(super) fn prompts(env_dir: &tempfile::TempDir) -> PathBuf {
    let path = env_dir.path().join("prompts");
    fs::write(&path, "").unwrap();
    unsafe {
        std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &path);
    }
    path
}

pub(super) fn last_prompt(log: &Path) -> String {
    let log = fs::read_to_string(log).unwrap();
    let asked: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    store::field(&asked["prompt"][0], "text").to_owned()
}

#[tokio::test]
async fn every_way_to_start_an_engine_refuses_with_the_same_words() {
    let env = server().await;
    let (space, _, _, able) = setup_proposal_session(&env).await;
    let weak = agent(
        &env,
        "Weak",
        json!({"engine_id": "eng_askmode", "can_lead": true, "space_ids": [space]}),
    )
    .await;
    let unable = session(&env, &space, &weak, "weak").await;
    edit(&env, "session", &unable, |row| {
        row["access"] = json!("plan")
    })
    .await;
    let ways = [
        ("messages", json!({"text": "go"})),
        ("model", json!({"model_id": "small"})),
        ("side-question", json!({"question": "why?"})),
    ];
    let check = async |id: &str, want: (u16, &str, &str), what: &str| {
        for (way, body) in &ways {
            let answer = send(&env, &format!("/sessions/{id}/{way}"), body.clone()).await;
            refused(answer, want.0, want.1, want.2, &format!("{way}, {what}"));
        }
        assert!(!env.daemon.turns.busy(id), "{what}");
        let said = items(&env, &format!("/sessions/{id}/messages")).await;
        assert!(said.is_empty(), "{what}: {said:?}");
    };
    check(&unable, NO_READ_ONLY, "plan level").await;
    let _gone = NoProgram::new(&env);
    check(&able, NO_PROGRAM, "no program").await;
    check(&unable, NO_READ_ONLY, "both: reading comes first").await;
}

#[tokio::test]
async fn a_lead_is_told_everything_in_this_order() {
    let env = server().await;
    let (space, kai, tess, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let docs = json!({"id": "src_docs", "name": "Docs", "kind": "folder", "path": "/docs"});
    seed(&env, "source", &space, docs).await;
    let other = json!({"id": "src_other", "name": "other", "kind": "repo", "path": "/other", "url": "https://x.test/other"});
    seed(&env, "source", &space, other).await;
    let made =
        json!({"mode": "branch", "source_id": source, "lead_agent_id": kai, "title": "Work"});
    let path = format!("/spaces/{space}/sessions");
    let made = env.call(Method::POST, &path, Some(made), 201).await;
    let id = store::field(&made, "id");
    let goal = json!({"id": "gol_1", "space_id": space, "session_id": id, "title": "Plan B", "status": "proposed"});
    seed(&env, "goal", &space, goal).await;
    let handoff = json!({"id": "hof_1", "title": "Look", "agent": {"id": tess, "name": "Tess"}, "target": {},
        "state": "accepted", "status": "done", "result": "Fine", "created_at": store::now()});
    seed(&env, "handoff", id, handoff).await;
    let note = json!({"title": "Pytest tip", "body": "Run pytest first", "scope": "agent", "scope_id": kai});
    let note = env.call(Method::POST, "/memory", Some(note), 201).await;
    super::memory_g11::pin(&env, store::field(&note, "id")).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let dir = tempfile::tempdir().unwrap();
    let log = prompts(&dir);
    let messages = format!("/sessions/{id}/messages");
    for text in ["first words", "second words"] {
        env.daemon.peers.clear();
        let (status, answer) = send(&env, &messages, json!({"text": text})).await;
        assert_eq!(status, 202, "{answer}");
        wait_for(
            || async { env.daemon.turns.status(&kai) == "idle" },
            "an idle agent",
        )
        .await;
    }
    let trees = get(&env, &format!("/spaces/{space}/tree")).await;
    let tree = trees["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|repo| repo["worktrees"][0]["path"].as_str())
        .unwrap()
        .to_owned();
    let told = last_prompt(&log);
    let mut rest = told.as_str();
    for piece in [
        "Agent: Kai (lead)\n",
        "Answer quick read-only requests (listing PRs, a status check, a lookup) directly with your tools.",
        "Space: Proposal Space\n",
        &format!(
            "Your working directory is the session worktree {tree}. Your shell already starts there: run commands directly and do not prefix them with cd.\n"
        ),
        "Handoffs (`handoff` tool). Agents in this space:\nOther agents:\n",
        domain::memory::REFLECTION,
        "Open proposed goals in this session (pass `goal_id` to `goal_propose` to revise in place):\n- gol_1 — Plan B\n",
        "Latest handoffs from this chat:\n- “Look” to Tess: done — Fine\n",
        "Pytest tip",
        "user: first words\nagent: ok\n",
        "\nTask\nsecond words",
    ] {
        let at = rest
            .find(piece)
            .unwrap_or_else(|| panic!("{piece:?} is missing or too early in: {told}"));
        rest = &rest[at + piece.len()..];
    }
    assert_eq!(rest, "");
    // The path of a repository is not told, or an engine leaves its worktree for it.
    for line in [
        "\n- app  ",
        "\n- Docs /docs \n",
        "\n- other  https://x.test/other\n",
    ] {
        assert!(told.contains(line), "{line:?} in {told}");
    }
    assert!(!told.contains("user: second words"));
}

#[tokio::test]
async fn a_side_question_is_asked_apart_from_the_chat() {
    let env = server().await;
    let (_, kai, _, id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": " Because. "}]]}));
    let dir = tempfile::tempdir().unwrap();
    let log = prompts(&dir);
    let path = format!("/sessions/{id}/side-question");
    let body = json!({"question": " why? ", "quote": "one\ntwo", "message_id": "msg_x",
        "history": [{"role": "user", "text": "a"}, {"role": "assistant", "text": "b"}]});
    let before = events(&env, "%").await.len();
    let want = json!({"answer": "Because.", "agent_id": kai, "engine_id": "eng_fake"});
    assert_eq!(send(&env, &path, body).await, (200, want.clone()));
    let told = last_prompt(&log);
    assert!(told.starts_with("Agent: Kai (lead)\n"), "{told}");
    let asked = "Answer the following isolated side question concisely and directly. This is a read-only side panel: do not modify files or run commands.\n\nQuoted excerpt:\n> one\n> two\n\nSide-question history:\nuser: a\nassistant: b\n\nQuestion:\nwhy?";
    assert!(told.ends_with(asked), "{told}");
    let direct = format!("/agents/{kai}/chat/side-question");
    assert_eq!(
        send(&env, &direct, json!({"question": "why?"})).await,
        (200, want)
    );
    assert!(last_prompt(&log).ends_with("run commands.\n\nQuestion:\nwhy?"));
    assert_eq!(events(&env, "%").await.len(), before, "nothing is told");
    assert!(items(&env, "/runs").await.is_empty());

    edit(&env, "agent", &kai, |agent| {
        agent["budget_monthly_usd"] = json!(0)
    })
    .await;
    let (status, answer) = send(&env, &path, json!({"question": "why?"})).await;
    assert_eq!((status, &answer["code"]), (402, &json!("budget_exhausted")));
    edit(&env, "session", &id, |row| row["lead_agent_id"] = json!("")).await;
    refused(
        send(&env, &path, json!({"question": "why?"})).await,
        409,
        "invalid_transition",
        "Add a lead agent to this space",
        "no lead",
    );
}

#[tokio::test]
async fn testing_an_engine_answers_what_it_can_and_lets_its_agent_say_hello() {
    let env = server().await;
    let (space, kai, tess, _) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "Hello"}]]}));
    let test = async |body: Value| send(&env, "/engines/eng_fake/test", body).await;
    let (status, mut answer) = test(json!({})).await;
    assert_eq!(status, 200, "{answer}");
    let timings = answer.as_object_mut().unwrap().remove("timings_ms");
    assert!(timings.is_some_and(|timings| timings.is_object()));
    let capabilities = answer["agent_capabilities"].take();
    assert_eq!(capabilities["mcpCapabilities"]["http"], true);
    let models = answer["models"].take();
    assert!(models.is_object(), "{models}");
    assert_eq!(
        answer,
        json!({"ok": true, "protocol_version": 1, "agent_capabilities": null, "mcp_http": true,
            "available_commands": [], "models": null, "skills": [], "welcome_started": false})
    );

    let hello = async |agent: &str| {
        let (status, answer) = test(json!({"agent_id": agent, "space_id": space})).await;
        assert_eq!(status, 200, "{answer}");
        answer["welcome_started"].clone()
    };
    assert_eq!(hello(&tess).await, false, "it runs on another engine");
    edit(&env, "agent", &kai, |agent| {
        agent["budget_monthly_usd"] = json!(0)
    })
    .await;
    assert_eq!(hello(&kai).await, false, "no money");
    assert_eq!(events(&env, "budget.exhausted").await.len(), 2);
    edit(&env, "agent", &kai, |agent| {
        agent["budget_monthly_usd"] = Value::Null
    })
    .await;
    assert_eq!(hello(&kai).await, true);
    wait_for(
        || async { env.daemon.turns.status(&kai) == "idle" },
        "the hello",
    )
    .await;
    assert_eq!(hello(&kai).await, false, "once");

    // The record of an archived space is still read for the hello, as the route reads it.
    let second = agent(
        &env,
        "Second",
        json!({"engine_id": "eng_fake", "space_ids": [space]}),
    )
    .await;
    edit(&env, "space", &space, |space| {
        space["archived"] = json!(true)
    })
    .await;
    assert_eq!(hello(&second).await, true);

    for (body, want) in [
        (json!([]), 400),
        (json!({"agent_id": "agt_none"}), 404),
        (json!({"space_id": "spc_none"}), 404),
    ] {
        assert_eq!(test(body.clone()).await.0, want, "{body}");
    }
    let (status, _) = send(&env, "/engines/eng_none/test", json!({})).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_reply_that_never_got_its_files_to_the_engine_names_no_memory() {
    let env = server().await;
    let (_, _, _, id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "never"}]]}));
    let folder = env.data.join("attachments");
    let _ = fs::remove_dir_all(&folder);
    fs::write(folder, "not a folder").unwrap();
    let files = json!([{"path": "a.txt", "data": "aGk="}]);
    let message =
        json!({"text": "hi", "attachments": [{"name": "a", "kind": "file", "files": files}]});
    let (status, answer) = send(&env, &format!("/sessions/{id}/messages"), message).await;
    assert_eq!(status, 202, "{answer}");
    wait_for(
        || async {
            let said = items(&env, &format!("/sessions/{id}/messages")).await;
            said.iter().any(|message| message["state"] == "failed")
        },
        "the failed reply",
    )
    .await;
    let said = items(&env, &format!("/sessions/{id}/messages")).await;
    assert_eq!(
        said.last().unwrap()["memory"],
        json!({"retrieval":"unavailable","included":[],"learning":"unavailable","writes":[]})
    );
}

#[tokio::test]
async fn a_bad_effort_is_refused_only_after_the_chat_and_its_engine() {
    let env = server().await;
    let (status, answer) = send(
        &env,
        "/sessions/ses_none/model",
        json!({"model_id": "small", "effort_id": ""}),
    )
    .await;
    assert_eq!(status, 404, "{answer}");
}
