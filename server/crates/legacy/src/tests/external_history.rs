use std::fs;
use std::path::Path;

use axum::http::Method;
use laravel::db::sqlx;
use serde_json::{Value, json};

use super::{
    probe_proposal_engines, send_session_msg, server, set_fake_script, setup_proposal_session,
    wait_for,
};
use crate::external_history::scan;
use crate::store;

fn write(path: &Path, lines: &[Value], junk: bool) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    if junk {
        text.insert_str(0, "{not json\n\n");
        text.push_str("{\"type\":\"user\",\"trunc");
    }
    fs::write(path, text).unwrap();
}

fn claude_line(role: &str, text: Value, cwd: &str, at: &str) -> Value {
    json!({"type":role,"sessionId":"c-1","cwd":cwd,"timestamp":at,"message":{"role":role,"content":text}})
}

fn codex_message(role: &str, text: &str, at: &str) -> Value {
    let kind = if role == "user" {
        "input_text"
    } else {
        "output_text"
    };
    json!({"timestamp":at,"type":"response_item","payload":{"type":"message","role":role,"content":[{"type":kind,"text":text}]}})
}

fn fixtures(root: &Path) {
    let cwd = "/tmp/ext-hist/repo/wt-a";
    write(
        &root.join("claude/-tmp-ext-hist/c-1.jsonl"),
        &[
            json!({"type":"queue-operation","sessionId":"c-1"}),
            claude_line(
                "user",
                json!("<command-name>/clear</command-name>"),
                cwd,
                "2026-12-01T10:00:00.000Z",
            ),
            claude_line(
                "user",
                json!("Fix   the\nlogin   bug"),
                cwd,
                "2026-12-01T10:00:01.000Z",
            ),
            claude_line(
                "assistant",
                json!([{"type":"thinking","thinking":"x"},{"type":"text","text":"Looking at auth.rs now"}]),
                cwd,
                "2026-12-01T10:00:05.000Z",
            ),
            claude_line(
                "user",
                json!([{"type":"tool_result","content":"SECRET=hunter2"}]),
                cwd,
                "2026-12-01T10:00:06.000Z",
            ),
        ],
        true,
    );
    // Its first sessionId repeats the one in c-1.jsonl: the file name must still win.
    write(
        &root.join("claude/-tmp-ext-hist/other-stem.jsonl"),
        &[claude_line(
            "user",
            json!("Quote the path"),
            "/tmp/it's dir",
            "2026-12-03T10:00:00.000Z",
        )],
        false,
    );
    write(
        &root.join("claude/-tmp-ext-hist/side.jsonl"),
        &[
            json!({"type":"user","isSidechain":true,"sessionId":"s","cwd":cwd,"message":{"content":"subagent"}}),
        ],
        false,
    );
    write(
        &root.join("claude/-tmp-ext-hist/c-1/subagents/agent-1.jsonl"),
        &[claude_line(
            "user",
            json!("nested subagent"),
            cwd,
            "2026-12-01T10:00:00.000Z",
        )],
        false,
    );
    write(
        &root.join("codex/2026/12/02/rollout-x.jsonl"),
        &[
            json!({"timestamp":"2026-12-02T09:00:00.000Z","type":"session_meta","payload":{"id":"x-1","cwd":"/tmp/ext-hist/repo","timestamp":"2026-12-02T09:00:00.000Z"}}),
            json!({"type":"session_meta","payload":{"id":"x-parent","cwd":"/tmp"}}),
            codex_message(
                "user",
                "# AGENTS.md instructions for /tmp",
                "2026-12-02T09:00:01.000Z",
            ),
            codex_message("developer", "ignore me", "2026-12-02T09:00:01.000Z"),
            codex_message(
                "user",
                "Add a retry to the uploader",
                "2026-12-02T09:00:02.000Z",
            ),
            codex_message(
                "assistant",
                "Added retry with backoff.",
                "2026-12-02T09:00:09.000Z",
            ),
        ],
        true,
    );
    write(
        &root.join("claude/-tmp-legos/legos-1.jsonl"),
        &[claude_line(
            "user",
            json!("Ran by Legos"),
            "/home/u/.legos/worktrees/wt_1",
            "2026-12-04T10:00:00.000Z",
        )],
        false,
    );
    let mut bad = fs::read(root.join("codex/2026/12/02/rollout-x.jsonl")).unwrap();
    bad.splice(
        0..0,
        b"{\"type\":\"user\",\"x\":\"\xff\xfe\"}\n".iter().copied(),
    );
    fs::write(root.join("codex/2026/12/02/rollout-x.jsonl"), bad).unwrap();
    std::os::unix::fs::symlink(root.join("codex"), root.join("codex/2026/12/loop")).unwrap();
    write(
        &root.join("codex/2026/12/02/rollout-sub.jsonl"),
        &[
            json!({"type":"session_meta","payload":{"id":"x-2","cwd":"/tmp","parent_thread_id":"x-1","source":{"subagent":{}}}}),
        ],
        false,
    );
}

async fn external(env: &super::Env, query: &str) -> Vec<Value> {
    let list = env
        .call(Method::GET, &format!("/history/external{query}"), None, 200)
        .await;
    list["items"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn indexes_claude_and_codex_transcripts_by_scope() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    fixtures(dir.path());
    let (claude, codex) = (dir.path().join("claude"), dir.path().join("codex"));
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for stmt in [
                "DELETE FROM external_sessions",
                "DELETE FROM engine_sessions",
            ] {
                sqlx::query(stmt).execute(&mut *db).await.unwrap();
            }
            for (id, kind, parent, path) in [
                ("spc_a", "space", "", ""),
                ("spc_b", "space", "", ""),
                ("src_a", "source", "spc_a", "/tmp/ext-hist/repo"),
                ("src_b", "source", "spc_b", "/tmp/ext-hist/other"),
                ("wt_a", "worktree", "src_a", "/tmp/ext-hist/repo/wt-a"),
            ] {
                store::add(
                    &mut db,
                    kind,
                    parent,
                    &json!({"id":id,"path":path,"kind":"repo"}),
                )
                .await
                .unwrap();
            }
        })
        .await;
    let first = env
        .app
        .scope(async || scan(claude.clone(), codex.clone()).await.unwrap())
        .await;
    assert_eq!(first, 6, "nested subagent files are never opened");
    let again = env
        .app
        .scope(async || scan(claude.clone(), codex.clone()).await.unwrap())
        .await;
    assert_eq!(again, 0, "unchanged files come from the cache");

    let all = external(&env, "").await;
    assert_eq!(
        all.len(),
        3,
        "subagent and sidechain transcripts are skipped: {all:?}"
    );
    let claude_row = all.iter().find(|row| row["id"] == "c-1").unwrap();
    assert_eq!(claude_row["id"], "c-1");
    assert_eq!(claude_row["title"], "Fix the login bug");
    assert_eq!(claude_row["snippet"], "Looking at auth.rs now");
    assert_eq!(claude_row["messages"], 2);
    assert_eq!(claude_row["worktree_id"], "wt_a");
    assert_eq!(claude_row["space_id"], "spc_a");
    assert_eq!(
        claude_row["resume_command"],
        "cd '/tmp/ext-hist/repo/wt-a' && claude --resume 'c-1'"
    );
    assert!(!claude_row.to_string().contains("hunter2"));
    let quoted = all
        .iter()
        .find(|row| row["title"] == "Quote the path")
        .unwrap();
    assert_eq!(quoted["id"], "other-stem");
    assert_eq!(
        quoted["resume_command"],
        r"cd '/tmp/it'\''s dir' && claude --resume 'other-stem'"
    );
    let codex_row = all.iter().find(|row| row["engine"] == "codex").unwrap();
    assert_eq!(codex_row["title"], "Add a retry to the uploader");
    assert_eq!(codex_row["messages"], 2);
    assert_eq!(codex_row["worktree_id"], Value::Null);
    assert_eq!(
        codex_row["resume_command"],
        "cd '/tmp/ext-hist/repo' && codex resume 'x-1'"
    );

    assert_eq!(external(&env, "?space_id=spc_a").await.len(), 2);
    assert_eq!(external(&env, "?space_id=spc_b").await.len(), 0);
    let tree = external(&env, "?worktree_id=wt_a").await;
    assert_eq!((tree.len(), tree[0]["id"].clone()), (1, json!("c-1")));
    assert_eq!(external(&env, "?q=retry").await.len(), 1);
    let page = env
        .call(Method::GET, "/history/external?limit=1", None, 200)
        .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["next_cursor"], "1");
    let second = env
        .call(Method::GET, "/history/external?limit=1&cursor=1", None, 200)
        .await;
    let (a, b) = (&page["items"][0]["id"], &second["items"][0]["id"]);
    assert!(a != b && second["items"].as_array().unwrap().len() == 1);
    let bare = env
        .client
        .get(format!("{}/history/external", env.base))
        .send()
        .await
        .unwrap();
    assert_eq!(bare.status().as_u16(), 401);

    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(&mut db, "session", "spc_a", &json!({"id":"chat_1"})).await.unwrap();
            store::add(&mut db, "agent", "", &json!({"id":"agt_1"})).await.unwrap();
            sqlx::query("INSERT INTO engine_sessions (chat_id,agent_id,engine_key,native_id) VALUES ('chat_1','agt_1','claude','c-1')")
                .execute(&mut *db).await.unwrap();
            sqlx::query("INSERT INTO started_native_ids (native_id) VALUES ('other-stem')")
                .execute(&mut *db).await.unwrap();
        })
        .await;
    let deduped = external(&env, "").await;
    assert_eq!(
        deduped.len(),
        1,
        "a session Legos started is listed only in Legos"
    );

    assert_eq!(
        external(&env, "?q=RETRY").await.len(),
        1,
        "search ignores case"
    );
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let pair = env
        .call(
            Method::POST,
            "/pair",
            Some(json!({"device_name":"Phone","platform":"ios","code":code["code"]})),
            201,
        )
        .await;
    let remote = env
        .client
        .get(format!("{}/history/external", env.base))
        .bearer_auth(store::field(&pair, "token"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        remote.status().as_u16(),
        403,
        "only the owner's terminal-capable device reads transcripts"
    );
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("UPDATE entities SET data = json_set(data,'$.archived',json('true')) WHERE id = 'spc_a'")
                .execute(&mut *db).await.unwrap();
        })
        .await;
    assert_eq!(
        external(&env, "?space_id=spc_a").await.len(),
        0,
        "archived spaces own no sessions"
    );

    fs::remove_file(codex.join("2026/12/02/rollout-x.jsonl")).unwrap();
    env.app
        .scope(async || scan(claude.clone(), codex.clone()).await.unwrap())
        .await;
    let count: i64 = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM external_sessions WHERE path LIKE '%rollout-x%'",
            )
            .fetch_one(&mut *db)
            .await
            .unwrap()
        })
        .await;
    assert_eq!(count, 0, "deleted transcripts leave the cache");
}

#[tokio::test]
async fn a_turn_remembers_its_native_session_id() {
    let env = server().await;
    let (_, _, _, session_id) = setup_proposal_session(&env).await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "Done."}]]}));
    probe_proposal_engines(&env).await;
    send_session_msg(&env, &session_id, "native-1", "hello").await;
    wait_for(
        || async {
            env.app
                .scope(async || {
                    let mut db = store::connection().await.unwrap();
                    sqlx::query_scalar::<_, i64>(
                        "SELECT COUNT(*) FROM engine_sessions JOIN started_native_ids USING (native_id)",
                    )
                    .fetch_one(&mut *db)
                    .await
                    .unwrap()
                })
                .await
                > 0
        },
        "native id remembered",
    )
    .await;
}

#[tokio::test]
async fn upgrading_remembers_the_sessions_legos_already_had() {
    use sqlx::Connection;
    let mut db = sqlx::SqliteConnection::connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE engine_sessions (native_id TEXT NOT NULL);
         INSERT INTO engine_sessions VALUES ('old-1'), ('old-1');",
    )
    .execute(&mut db)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../database/migrations/0010_external_sessions.sql"
    ))
    .execute(&mut db)
    .await
    .unwrap();
    let ids: Vec<String> = sqlx::query_scalar("SELECT native_id FROM started_native_ids")
        .fetch_all(&mut db)
        .await
        .unwrap();
    assert_eq!(ids, ["old-1"]);
}
