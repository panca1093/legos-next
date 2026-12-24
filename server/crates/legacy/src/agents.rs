//! The use cases of an agent's identity live in the new crates; this wires them to old code.

use std::path::Path;

use application::agents::ports::{Adapters, Files, Identities};
use application::agents::{self, Agents, Refusal};
use application::ports::Changes;
use domain::agents::Name;
use domain::{Error, Result};
use infrastructure::agents::{AgentFolders, Host, read, write};
use infrastructure::db::{Session, SqliteDatabase};
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::prelude::Router;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http, hub,
    hub::ActivityLog,
    mcp, store,
    store::field,
};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Files = AgentFolders;
    type Changes = Stream;
}

pub struct Stream(watch::Sender<()>);

impl Changes for Stream {
    fn notify(&self) {
        self.0.send_replace(());
    }
}

pub fn of(daemon: &Daemon) -> Agents<Legacy> {
    Agents {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        files: folders(&daemon.config.data),
        changes: Stream(daemon.changed.clone()),
    }
}

pub fn folders(data: &Path) -> AgentFolders {
    AgentFolders(data.into())
}

/// Fails when the folder of an agent is not a plain folder of ours.
pub fn check_folder(data: &Path, id: &str) -> Result<()> {
    folders(data).folder(id).map(drop)
}

pub fn routes(route: &mut Router) {
    api::agents::routes::<Legacy>(route);
}

fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}

impl Host for ActivityLog {
    async fn files_changed(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
        files: &[&'static str],
    ) -> Result<()> {
        let told = async {
            let (agent, _) = store::get(db, "agent", agent).await?;
            announce(db, &agent, files, None).await
        };
        told.await.map_err(|_: http::Error| Error::internal())
    }
}

impl From<Refusal> for http::Error {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Error(error) => error.into(),
            Refusal::ChangedOnDisk(found) => Self::changed_on_disk(&found),
        }
    }
}

/// Makes the files of a new agent, and remembers them in it.
pub async fn provision(data: &Path, agent: &mut Value) -> Result<()> {
    let mut identity = read(agent);
    agents::provision(&folders(data), &mut identity).await?;
    write(&identity, agent);
    Ok(())
}

/// Writes a new SOUL.md and remembers it in the agent. Returns the changed files.
pub async fn save_soul(
    data: &Path,
    agent: &mut Value,
    expected: &str,
    text: &str,
) -> std::result::Result<Vec<&'static str>, Refusal> {
    let mut identity = read(agent);
    let files = folders(data);
    let (_, changed) =
        agents::write_file(&files, &mut identity, Name::Soul, expected, text).await?;
    write(&identity, agent);
    Ok(changed)
}

pub async fn announce(
    db: &mut SqliteConnection,
    agent: &Value,
    changed: &[&str],
    chat: Option<&Chat>,
) -> http::Result<()> {
    let mut event = agent.clone();
    if !changed.is_empty() {
        event["changed_files"] = json!(changed);
    }
    hub::emit(db, "node", "agent.updated", &event).await?;
    if !changed.is_empty() {
        let standing;
        let chat = match chat {
            Some(chat) => chat,
            None => {
                standing = chat::ensure(db, Kind::Agent, field(agent, "id")).await?;
                &standing
            }
        };
        let text = format!("Updated {} applied.", changed.join(" and "));
        chat::write_message(
            db,
            chat,
            json!({"kind":"system"}),
            json!([{"type":"text","text":text}]),
            "completed",
        )
        .await?;
    }
    Ok(())
}

/// Takes in changes on disk and returns the agent as it is after them.
pub async fn sync(daemon: &Daemon, id: &str, chat: Option<&Chat>) -> http::Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let files = folders(&daemon.config.data);
    let changed = agents::sync(&mut within(&mut tx), &files, id).await?;
    let (agent, _) = store::get(&mut tx, "agent", id).await?;
    if !changed.is_empty() {
        announce(&mut tx, &agent, &changed, chat).await?;
    }
    tx.commit().await?;
    if !changed.is_empty() {
        hub::notify(daemon);
    }
    Ok(agent)
}

pub fn prompt(agent: &Value) -> String {
    read(agent).prompt()
}

pub async fn migrate(db: &mut SqliteConnection, data: &Path) -> Result<()> {
    agents::migrate(&mut within(db), &folders(data)).await
}

pub async fn is_purged(db: &mut SqliteConnection, id: &str) -> Result<bool> {
    Ok(within(db).purges().await?.iter().any(|purge| purge == id))
}

pub async fn add_purge(db: &mut SqliteConnection, id: &str) -> Result<()> {
    within(db).add_purge(id).await
}

pub async fn finish_purge(db: &mut SqliteConnection, data: &Path, id: &str) -> Result<()> {
    agents::finish_purge(&mut within(db), &folders(data), id).await
}

pub async fn propose(daemon: &Daemon, scope: &mcp::Scope, input: &Value) -> http::Result<Value> {
    Ok(api::agents::propose(&of(daemon), &scope.agent, input).await?)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[tokio::test]
    async fn migration_skips_unsafe_identity_and_retries_after_repair() {
        store::in_app(async || {
            let data = tempfile::tempdir().unwrap();
            let mut db = store::connection().await.unwrap();
            let bad = store::id("agt");
            let good = store::id("agt");
            for id in [&bad, &good] {
                store::add(&mut db, "agent", "", &json!({"id":id,"soul":"Legacy"}))
                    .await
                    .unwrap();
            }
            let root = data.path().join("agents");
            let outside = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(outside.path(), &root).unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
            fs::remove_file(&root).unwrap();
            fs::create_dir_all(root.join(&bad)).unwrap();
            let soul = root.join(&bad).join("SOUL.md");
            fs::write(&soul, "Manual").unwrap();
            let link = data.path().join("other");
            fs::hard_link(&soul, &link).unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            assert!(store::get(&mut db, "agent", &bad).await.unwrap().0["soul_hash"].is_null());
            assert!(store::get(&mut db, "agent", &good).await.unwrap().0["soul_hash"].is_string());
            fs::remove_file(link).unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            assert_eq!(
                store::get(&mut db, "agent", &bad).await.unwrap().0["soul"],
                "Manual"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn migration_prefers_disk_and_preserves_permissions() {
        store::in_app(async || {
            let data = tempfile::tempdir().unwrap();
            let id = store::id("agt");
            let folder = data.path().join("agents").join(&id);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("SOUL.md"), "Manual identity").unwrap();
            let mut db = store::connection().await.unwrap();
            store::add(
                &mut db,
                "agent",
                "",
                &json!({"id":id,"soul":"Legacy identity"}),
            )
            .await
            .unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            let (agent, version) = store::get(&mut db, "agent", &id).await.unwrap();
            assert_eq!(agent["soul"], "Manual identity");
            assert_eq!(
                agent["instructions"],
                read(&json!({})).text_for(Name::Instructions)
            );
            migrate(&mut db, data.path()).await.unwrap();
            assert_eq!(store::get(&mut db, "agent", &id).await.unwrap().1, version);
            assert_eq!(
                fs::metadata(&folder).unwrap().permissions().mode() & 0o777,
                0o700
            );
            for name in ["SOUL.md", "AGENTS.md", "agent.json"] {
                assert_eq!(
                    fs::metadata(folder.join(name))
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o777,
                    0o600
                );
            }
        })
        .await;
    }
}
