use std::fs;
use std::os::unix::fs::PermissionsExt;

use application::ports::{Database, Events, Transaction};
use infrastructure::db::{Session, SqliteDatabase};
use infrastructure::events::Stored;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use serde_json::{Value, json};

use super::server;
use crate::{hub::ActivityLog, store};

struct Noted;

impl Stored for Noted {
    fn topic(&self) -> String {
        "node".into()
    }
    fn kind(&self) -> &'static str {
        "memory.saved"
    }
    fn payload(&self) -> Value {
        json!({"note_id": "mem_base"})
    }
}

/// Stands for a use case of the new crates: it sees only the interface.
async fn announce(tx: &mut impl Events<Noted>) -> domain::Result<()> {
    tx.publish(&Noted).await
}

async fn counts(db: &mut SqliteConnection) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM entities WHERE id = 'spc_base'),
                (SELECT count(*) FROM events WHERE type = 'memory.saved'),
                (SELECT count(*) FROM activity WHERE action = 'memory.saved')",
    )
    .fetch_one(db)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_use_case_inside_an_open_transaction_is_saved_or_undone_with_it() {
    store::in_app(async || {
        let mut db = store::connection().await.unwrap();
        for (commit, want) in [(false, (0, 0, 0)), (true, (1, 1, 1))] {
            let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            store::add(&mut tx, "space", "", &json!({"id": "spc_base"}))
                .await
                .unwrap();
            announce(&mut Session::within(&mut tx, ActivityLog))
                .await
                .unwrap();
            if commit {
                tx.commit().await.unwrap();
            } else {
                drop(tx);
            }
            assert_eq!(counts(&mut db).await, want, "commit: {commit}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_use_case_owned_transaction_saves_only_on_commit() {
    store::in_app(async || {
        let database = SqliteDatabase {
            activity: ActivityLog,
        };
        for (commit, want) in [(false, 0), (true, 1)] {
            let mut tx = database.begin().await.unwrap();
            announce(&mut tx).await.unwrap();
            if commit {
                tx.commit().await.unwrap();
            } else {
                drop(tx);
            }
            let mut db = store::connection().await.unwrap();
            assert_eq!(counts(&mut db).await.1, want, "commit: {commit}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_git_hook_of_the_repo_sees_no_token() {
    let _env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir(&repo).unwrap();
    let git = |args: &'static [&'static str]| crate::http::workspace::git(&repo, args);
    git(&["init", "-b", "main"]).await.unwrap();
    git(&["config", "user.name", "Test"]).await.unwrap();
    git(&["config", "user.email", "test@example.com"])
        .await
        .unwrap();
    let seen = dir.path().join("seen");
    let hook = repo.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(
        &hook,
        format!("#!/bin/sh\necho \"[$GH_TOKEN]\" > '{}'\n", seen.display()),
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    unsafe { std::env::set_var("GH_TOKEN", "secret-gh") };
    let commit = git(&["commit", "--allow-empty", "-m", "one"]).await;
    unsafe { std::env::remove_var("GH_TOKEN") };
    commit.unwrap();
    assert_eq!(fs::read_to_string(&seen).unwrap().trim(), "[]");
}
