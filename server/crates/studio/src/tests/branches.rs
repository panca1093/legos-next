//! The folder is the workspace; its branch is what git says now (spec-workspace-folders.md, R1 to R4).

use super::chat::{items, seed, send};
use super::goals::{attach, repo};
use super::spaces::get;
use super::turn_start::{last_prompt, prompts};
use super::*;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

async fn open(env: &Env, space: &str, body: Value) -> Value {
    let path = format!("/spaces/{space}/sessions");
    env.call(Method::POST, &path, Some(body), 201).await
}

/// Sends a message and gives the state and error of the answer once the agent is done.
async fn ask(env: &Env, session: &str, agent: &str, text: &str) -> (Value, Value) {
    let path = format!("/sessions/{session}/messages");
    let (status, answer) = send(env, &path, json!({"text": text})).await;
    assert_eq!(status, 202, "{answer}");
    wait_for(
        || async { env.daemon.turns.status(agent) == "idle" },
        "an idle agent",
    )
    .await;
    let said = items(env, &path).await;
    let last = said.iter().rfind(|m| m["author"]["kind"] == "agent");
    let last = last.unwrap();
    (last["state"].clone(), last["error"].clone())
}

async fn trees(env: &Env, space: &str, source: &str) -> Vec<Value> {
    let tree = get(env, &format!("/spaces/{space}/tree")).await;
    let repos = tree["repos"].as_array().unwrap();
    let repo = repos.iter().find(|repo| repo["source"]["id"] == source);
    repo.unwrap()["worktrees"].as_array().unwrap().clone()
}

/// Lines that Studio wrote in the chat about a branch.
async fn told_in_chat(env: &Env, session: &str) -> Vec<String> {
    items(env, &format!("/sessions/{session}/messages"))
        .await
        .iter()
        .filter(|m| m["author"]["kind"] == "system")
        .filter_map(|m| m["parts"][0]["text"].as_str().map(str::to_owned))
        .filter(|text| text.starts_with("Branch changed"))
        .collect()
}

/// R1, R2 and R3 over every kind of folder and every way its branch can change, one after the other.
#[tokio::test]
async fn a_switch_of_branch_is_shown_and_told_once_and_never_stops_a_chat() {
    let env = server().await;
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let log = prompts(&dir);
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let mut broken = vec![];
    for (mode, first) in [("checkout", "main"), ("branch", "work")] {
        let folder = repo();
        let source = attach(&env, &space, mode, folder.path()).await;
        let made = json!({"mode": mode, "branch": first, "source_id": source, "lead_agent_id": kai, "title": mode});
        let made = open(&env, &space, made).await;
        let id = store::field(&made, "id");
        let path = trees(&env, &space, &source).await[0]["path"].clone();
        let path = PathBuf::from(path.as_str().unwrap());
        assert_eq!(ask(&env, id, &kai, "start").await.0, "completed");

        let mut before = first;
        let mut lines = 0;
        for (what, args, now) in [
            ("a new branch", vec!["switch", "-c", "feat/a"], "feat/a"),
            ("renamed", vec!["branch", "-m", "feat/b"], "feat/b"),
            ("no branch", vec!["switch", "--detach"], ""),
            ("back on a branch", vec!["switch", "feat/b"], "feat/b"),
        ] {
            let at = format!("{mode}, {what}");
            git(&path, &args);
            let shown = trees(&env, &space, &source).await[0]["branch"].clone();
            if shown != now {
                broken.push(format!("R1 {at}: shows {shown}"));
            }
            let (state, error) = ask(&env, id, &kai, "next").await;
            if state != "completed" {
                broken.push(format!("R2 {at}: {state} {error}"));
            }
            let name = |branch: &str| match branch {
                "" => "no branch".to_owned(),
                branch => format!("`{branch}`"),
            };
            let told = format!(
                "The branch of your working directory changed: it was {}, it is now {}.",
                name(before),
                name(now)
            );
            if !last_prompt(&log).contains(&told) {
                broken.push(format!("R3 {at}: the agent is not told"));
            }
            lines += 1;
            let _ = ask(&env, id, &kai, "again").await;
            if last_prompt(&log).contains("The branch of your working directory changed") {
                broken.push(format!("R3 {at}: the agent is told twice"));
            }
            let said = told_in_chat(&env, id).await;
            if said.len() != lines {
                broken.push(format!("R3 {at}: the chat has {} lines", said.len()));
            }
            before = now;
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// R2: a folder that is gone is another case, and still refuses.
#[tokio::test]
async fn a_folder_that_is_gone_still_refuses_a_message() {
    let env = server().await;
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let made =
        json!({"mode": "branch", "source_id": source, "lead_agent_id": kai, "title": "Work"});
    let made = open(&env, &space, made).await;
    let path = trees(&env, &space, &source).await[0]["path"].clone();
    fs::remove_dir_all(path.as_str().unwrap()).unwrap();
    let (state, error) = ask(&env, store::field(&made, "id"), &kai, "go").await;
    assert_eq!(
        (state, error),
        (
            json!("failed"),
            json!("The session worktree is unavailable")
        )
    );
}

/// R4: opened again on another branch, and with records that an older version doubled.
#[tokio::test]
async fn a_folder_has_one_workspace_on_whatever_branch_it_is_opened() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let made = |branch: &str| json!({"mode": "checkout", "branch": branch, "source_id": source, "lead_agent_id": kai, "title": branch});
    let first = open(&env, &space, made("main")).await;
    git(folder.path(), &["switch", "-c", "feat/a"]);
    let second = open(&env, &space, made("feat/a")).await;
    assert_eq!(first["worktree_id"], second["worktree_id"]);
    assert_eq!(trees(&env, &space, &source).await.len(), 1);

    let known = trees(&env, &space, &source).await[0].clone();
    let double = json!({"id": "wt_zz_double", "source_id": source, "kind": "session", "branch": "old", "path": known["path"],
        "external": true, "state": "active", "base_sha": known["base_sha"], "changed_files": 0});
    seed(&env, "worktree", &source, double).await;
    let old = json!({"id": "ses_old", "space_id": space, "mode": "checkout", "lead_agent_id": kai, "worktree_id": "wt_zz_double",
        "participants": [kai], "title": "Old", "source_id": source, "updated_at": store::now()});
    seed(&env, "session", &space, old).await;
    let shown = trees(&env, &space, &source).await;
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0]["sessions"].as_array().unwrap().len(), 3);
    assert_eq!(ask(&env, "ses_old", &kai, "go").await.0, "completed");
}

/// R3 with several chats in one folder: a switch in one is told in each, before its own next turn.
#[tokio::test]
async fn chats_that_share_a_folder_are_each_told_about_a_switch() {
    let env = server().await;
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let made = json!({"mode": "checkout", "branch": "main", "source_id": source, "lead_agent_id": kai, "title": "Chat"});
    let dir = tempfile::tempdir().unwrap();
    let log = prompts(&dir);
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let mut chats = vec![];
    for _ in 0..2 {
        let chat = open(&env, &space, made.clone()).await;
        let id = store::field(&chat, "id").to_owned();
        assert_eq!(ask(&env, &id, &kai, "start").await.0, "completed");
        chats.push(id);
    }
    git(folder.path(), &["switch", "-c", "feat/a"]);
    let mut broken = vec![];
    for id in &chats {
        let (state, error) = ask(&env, id, &kai, "next").await;
        if state != "completed" {
            broken.push(format!("{id}: {state} {error}"));
        }
        if !last_prompt(&log).contains("it was `main`, it is now `feat/a`") {
            broken.push(format!("{id}: the agent is not told"));
        }
        let lines = told_in_chat(&env, id).await.len();
        if lines != 1 {
            broken.push(format!("{id}: the chat has {lines} lines"));
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// R11 and R12: Studio's own folder for a chat has no branch until somebody makes one, and work in it is not lost.
#[tokio::test]
async fn a_worktree_of_studio_makes_no_branch_and_is_not_removed_with_work_only_it_has() {
    let env = server().await;
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let branches = || {
        git(
            folder.path(),
            &["for-each-ref", "--format=%(refname)", "refs/heads"],
        )
    };
    let made = async || {
        let body =
            json!({"mode": "branch", "source_id": source, "lead_agent_id": kai, "title": "Work"});
        let made = open(&env, &space, body).await;
        let tree = store::field(&made, "worktree_id").to_owned();
        let shown = trees(&env, &space, &source).await;
        let shown = shown.iter().find(|row| row["id"] == tree.as_str()).unwrap();
        assert_eq!(shown["branch"], "");
        let path = PathBuf::from(shown["path"].as_str().unwrap());
        let close = Some(json!({"in_history": true}));
        let id = format!("/sessions/{}", store::field(&made, "id"));
        env.call(Method::PATCH, &id, close, 200).await;
        (format!("/worktrees/{tree}"), path)
    };
    let work = |path: &Path| git(path, &["commit", "--allow-empty", "-m", "only here"]);

    let (tree, _) = made().await;
    assert_eq!(branches(), "refs/heads/main");
    env.call(Method::DELETE, &tree, None, 204).await;

    let (tree, path) = made().await;
    work(&path);
    let refused = env.call(Method::DELETE, &tree, None, 409).await;
    assert_eq!(
        refused["detail"],
        "This worktree has commits that are on no branch"
    );
    assert!(path.is_dir());
    git(&path, &["switch", "-c", "feat/kept"]);
    env.call(Method::DELETE, &tree, None, 204).await;
    assert_eq!(branches(), "refs/heads/feat/kept\nrefs/heads/main");
}

/// R10: the repository folder as it is, without naming a branch.
#[tokio::test]
async fn a_chat_in_the_repository_folder_takes_what_is_checked_out() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    for (args, now) in [
        (vec!["switch", "-c", "feat/a"], "feat/a"),
        (vec!["switch", "--detach"], ""),
    ] {
        git(folder.path(), &args);
        let body = json!({"mode": "checkout", "source_id": source, "lead_agent_id": kai});
        let made = open(&env, &space, body).await;
        assert_eq!(trees(&env, &space, &source).await[0]["branch"], now);
        let (state, error) = ask(&env, store::field(&made, "id"), &kai, "go").await;
        assert_eq!(state, "completed", "{error}");
    }
    assert_eq!(trees(&env, &space, &source).await.len(), 1);
}

/// R3 and R13: a fork keeps the history, so what that says about branches is not said again, and its start.
#[tokio::test]
async fn a_fork_is_not_told_again_what_its_history_says() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai": [[{"text": "ok"}]]}));
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let dir = tempfile::tempdir().unwrap();
    let log = prompts(&dir);
    let body = json!({"mode": "checkout", "source_id": source, "lead_agent_id": kai});
    let made = open(&env, &space, body).await;
    let id = store::field(&made, "id");
    git(folder.path(), &["switch", "-c", "feat/a"]);
    ask(&env, id, &kai, "first").await;
    fs::write(folder.path().join("before-the-fork.txt"), "x\n").unwrap();
    git(folder.path(), &["add", "."]);
    git(folder.path(), &["commit", "-m", "work"]);
    let said = items(&env, &format!("/sessions/{id}/messages")).await;
    let from = json!({"message_id": said.last().unwrap()["id"]});
    let (status, fork) = send(&env, &format!("/sessions/{id}/fork"), from).await;
    assert_eq!(status, 201, "{fork}");
    let fork = store::field(&fork, "id");
    let tree = store::field(&made, "worktree_id");
    let diff = get(&env, &format!("/worktrees/{tree}/diff?session_id={fork}")).await;
    assert_eq!(diff["files"][0]["path"], "before-the-fork.txt", "{diff}");
    assert_eq!(ask(&env, fork, &kai, "second").await.0, "completed");
    assert_eq!(told_in_chat(&env, fork).await.len(), 1);
    assert!(!last_prompt(&log).contains("The branch of your working directory changed"));
}

/// R13: what a chat changed is measured from its own start, on whatever branch it is now.
#[tokio::test]
async fn the_changes_of_a_chat_are_those_since_it_started() {
    let env = server().await;
    let (space, kai, _, _) = setup_proposal_session(&env).await;
    let folder = repo();
    let source = attach(&env, &space, "app", folder.path()).await;
    let write = |dir: &Path, name: &str, commit: bool| {
        fs::write(dir.join(name), "x\n").unwrap();
        if commit {
            git(dir, &["add", "."]);
            git(dir, &["commit", "-m", name]);
        }
    };
    let changed = async |tree: &str, session: &str| {
        let path = format!("/worktrees/{tree}/diff?session_id={session}");
        let diff = env.call(Method::GET, &path, None, 200).await;
        let files = diff["files"].as_array().unwrap().iter();
        let mut names: Vec<String> = files
            .map(|file| store::field(file, "path").into())
            .collect();
        names.sort();
        names.join(" ")
    };
    let chat = async |body: Value| {
        let mut body = body;
        body["source_id"] = json!(source);
        body["lead_agent_id"] = json!(kai);
        let made = open(&env, &space, body).await;
        let of = |key: &str| store::field(&made, key).to_owned();
        (of("worktree_id"), of("id"))
    };
    let home = folder.path();
    let (tree, first) = chat(json!({"mode": "checkout"})).await;
    write(home, "one.txt", true);
    git(home, &["switch", "-c", "feat/a"]);
    write(home, "two.txt", true);
    let (same, second) = chat(json!({"mode": "checkout"})).await;
    assert_eq!(tree, same);
    write(home, "three.txt", true);
    write(home, "loose.txt", false);
    assert_eq!(
        changed(&tree, &first).await,
        "loose.txt one.txt three.txt two.txt"
    );
    assert_eq!(changed(&tree, &second).await, "loose.txt three.txt");
    fs::remove_file(home.join("loose.txt")).unwrap();
    git(home, &["switch", "main"]);
    assert_eq!(changed(&tree, &first).await, "one.txt");
    assert_eq!(changed(&tree, &second).await, "", "nothing of its own here");

    let (own, third) = chat(json!({"mode": "branch"})).await;
    let path = trees(&env, &space, &source).await;
    let path = path.iter().find(|row| row["id"] == own.as_str()).unwrap()["path"].clone();
    let path = PathBuf::from(path.as_str().unwrap());
    write(&path, "four.txt", true);
    let (_, late) = chat(json!({"mode": "reuse", "worktree_id": own})).await;
    write(&path, "five.txt", true);
    assert_eq!(changed(&own, &third).await, "five.txt four.txt");
    assert_eq!(changed(&own, &late).await, "five.txt");

    let elsewhere = format!("/worktrees/{tree}/diff?session_id={third}");
    env.call(Method::GET, &elsewhere, None, 422).await;
}
