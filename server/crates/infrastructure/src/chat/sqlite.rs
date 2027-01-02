//! Records of chats in SQLite, and what old code answers about them.

use std::future::Future;
use std::ops::DerefMut;

use application::chat::answering;
use application::chat::ports::{Neighbours, Records};
use application::chat::run::Run;
use application::chat::send::AgentFacts;
use application::spaces::space as spaces;
use domain::chat::{
    ChatInfo, ChatKind, Event, NewSession, Permission, PreparedWorktree, Repo, Rule, RunFilter,
    Search, SessionChanges, SessionRecord, StoredRule, Summary, fork_keeps,
};
use domain::ops::Level;
use domain::{Error, Kind, Result};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::record::{PermissionRecord, RuleRecord};
use super::runs::run_view;
use super::{agent_facts, field, info};
use crate::db::{Session, all, internal, new_id, one, put, remove, time};
use crate::events::{Activity, Stored, emit};
use crate::ops::run_at;
use crate::spaces::git::worktree_live;

/// Chats, goals and engines of agents, in code that has not moved.
pub trait Host: Send + Sync {
    fn goal_chat(
        &self,
        db: &mut SqliteConnection,
        goal: &str,
    ) -> impl Future<Output = Option<Option<(ChatKind, String)>>> + Send;
}

fn session_record(data: String) -> Result<SessionRecord> {
    let value: Value = parse(&data)?;
    Ok(SessionRecord {
        id: field(&value, "id").into(),
        space_id: field(&value, "space_id").into(),
        worktree_id: value["worktree_id"].as_str().map(Into::into),
        title: field(&value, "title").into(),
        data,
    })
}

/// Messages of a chat, each with the number it was stored under.
pub async fn messages(
    db: &mut SqliteConnection,
    chat: &str,
    after: i64,
    limit: i64,
    latest: bool,
) -> Result<Vec<String>> {
    let query = if latest {
        "SELECT seq,data FROM (SELECT seq,data FROM messages WHERE chat_id = ? AND seq > ? ORDER BY seq DESC LIMIT ?) ORDER BY seq"
    } else {
        "SELECT seq,data FROM messages WHERE chat_id = ? AND seq > ? ORDER BY seq LIMIT ?"
    };
    let rows: Vec<(i64, String)> = sqlx::query_as(query)
        .bind(chat)
        .bind(after)
        .bind(limit)
        .fetch_all(db)
        .await
        .map_err(internal)?;
    rows.into_iter()
        .map(|(seq, data)| {
            let mut value: Value = parse(&data)?;
            value["seq"] = json!(seq);
            Ok(value.to_string())
        })
        .collect()
}

/// The stored chat of a session, an agent or an issue. A session that is not there is an error.
pub async fn lookup(
    db: &mut SqliteConnection,
    kind: ChatKind,
    external: &str,
) -> Result<Option<Value>> {
    let data: Option<String> = if kind == ChatKind::Session {
        Some(one(db, "session", external).await?.0)
    } else {
        sqlx::query_scalar("SELECT data FROM entities WHERE kind = ? AND parent = ? LIMIT 1")
            .bind(kind.name())
            .bind(external)
            .fetch_optional(db)
            .await
            .map_err(internal)?
    };
    data.as_deref().map(parse).transpose()
}

/// `lookup`, but the chat of an agent is made when it is missing, and the space must be open.
pub async fn ensure(
    db: &mut SqliteConnection,
    activity: &impl SpaceHosts,
    kind: ChatKind,
    external: &str,
) -> Result<Value> {
    if kind == ChatKind::Agent {
        one(db, "agent", external).await?;
    }
    let data = match lookup(db, kind, external).await? {
        Some(data) => data,
        None => {
            let data = json!({"id":new_id("ach"),"created_at":time(0),"agent_id":external});
            put(db, kind.name(), external, field(&data, "id"), &data).await?;
            data
        }
    };
    if kind != ChatKind::Agent {
        let mut tx = Session::within(db, activity.clone());
        spaces::get(&mut tx, field(&data, "space_id")).await?;
    }
    Ok(data)
}

/// Adds a message to a chat and tells it. `chat.kind` decides which field names the chat.
pub async fn write_message(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    chat: &ChatInfo,
    author: Value,
    parts: Value,
    state: &str,
) -> Result<Value> {
    let mut msg = json!({"id":new_id("msg"),"created_at":time(0),"author":author,"parts":parts,"state":state});
    let key = match chat.kind {
        ChatKind::Session => "session_id",
        _ => "chat_id",
    };
    msg[key] = json!(chat.id);
    if chat.kind == ChatKind::Agent {
        msg["agent_id"] = json!(chat.agent_id);
    }
    let seq: i64 =
        sqlx::query_scalar("INSERT INTO messages(id,chat_id,data) VALUES (?,?,?) RETURNING seq")
            .bind(field(&msg, "id"))
            .bind(&chat.id)
            .bind(msg.to_string())
            .fetch_one(&mut *db)
            .await
            .map_err(internal)?;
    msg["seq"] = json!(seq);
    emit(db, activity, &chat.topic(), "message.created", &msg).await?;
    Ok(msg)
}

pub async fn save_message(db: &mut SqliteConnection, msg: &Value) -> Result<()> {
    sqlx::query("UPDATE messages SET data = ? WHERE id = ?")
        .bind(msg.to_string())
        .bind(field(msg, "id"))
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// The path, request and answer kept for a device's key, while it is kept.
pub async fn replay(
    db: &mut SqliteConnection,
    device: &str,
    key: &str,
) -> Result<Option<(String, String, String)>> {
    sqlx::query_as(
        "SELECT path,request,response FROM idempotency WHERE device_id = ? AND key = ? AND expires_at > unixepoch()",
    )
    .bind(device)
    .bind(key)
    .fetch_optional(db)
    .await
    .map_err(internal)
}

/// Keeps an answer for a day.
pub async fn keep(
    db: &mut SqliteConnection,
    device: &str,
    key: &str,
    path: &str,
    request: &str,
    answer: &str,
) -> Result<()> {
    sqlx::query("DELETE FROM idempotency WHERE expires_at <= unixepoch()")
        .execute(&mut *db)
        .await
        .map_err(internal)?;
    sqlx::query("INSERT INTO idempotency VALUES (?,?,?,?,?,unixepoch()+86400)")
        .bind(device)
        .bind(key)
        .bind(path)
        .bind(request)
        .bind(answer)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// One message with its number, of this chat when one is named.
pub async fn message(
    db: &mut SqliteConnection,
    id: &str,
    chat: Option<&str>,
) -> Result<Option<Value>> {
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT seq, data FROM messages WHERE id = ?1 AND (?2 IS NULL OR chat_id = ?2)",
    )
    .bind(id)
    .bind(chat)
    .fetch_optional(db)
    .await
    .map_err(internal)?;
    let Some((seq, raw)) = row else {
        return Ok(None);
    };
    let mut message: Value = parse(&raw)?;
    message["seq"] = json!(seq);
    Ok(Some(message))
}

/// The stored record of a repository attached to this space.
pub async fn repository_of(db: &mut SqliteConnection, space: &str, source: &str) -> Result<Value> {
    let (data, _) = one(db, "source", source).await?;
    let source: Value = parse(&data)?;
    if source["space_id"] != space || source["kind"] != "repo" {
        return Err(Error::new(
            Kind::OutsideSpace,
            "Pick a repository attached to this space",
        ));
    }
    Ok(source)
}

/// A stored worktree, and whether its folder is still there.
async fn tree(db: &mut SqliteConnection, id: &str) -> Result<(Value, bool)> {
    let (data, _) = one(db, "worktree", id).await?;
    let tree: Value = parse(&data)?;
    let live = worktree_live(tree["external"] == true, field(&tree, "path"));
    Ok((tree, live))
}

fn view(row: &str) -> Result<String> {
    Ok(run_view(parse(row)?).to_string())
}

/// What the use cases of `spaces` ask of the areas around them.
pub trait SpaceHosts:
    crate::spaces::Host
    + crate::agents::Host
    + crate::ops::Host
    + crate::memory::Host
    + Activity
    + Clone
{
}
impl<T> SpaceHosts for T where
    T: crate::spaces::Host
        + crate::agents::Host
        + crate::ops::Host
        + crate::memory::Host
        + Activity
        + Clone
{
}

fn parse<T: serde::de::DeserializeOwned>(data: &str) -> Result<T> {
    serde_json::from_str(data).map_err(internal)
}

impl<C, A> Records for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Activity,
{
    async fn runs(&mut self, filter: &RunFilter) -> Result<Vec<String>> {
        let rows: Vec<String> = sqlx::query_scalar(concat!(
            "SELECT data FROM entities WHERE kind='run' AND (?1 IS NULL OR json_extract(data,'$.space_id')=?1)
             AND (?2 IS NULL OR json_extract(data,'$.agent_id')=?2) AND (?3 IS NULL OR json_extract(data,'$.issue_id')=?3)
             AND (?4 IS NULL OR json_extract(data,'$.session_id')=?4)
             AND (?5 IS NULL OR json_extract(data,'$.chat_id')=?5)
             AND (?6 IS NULL OR json_extract(data,'$.chat_kind')=?6
                  OR (?6='session' AND json_extract(data,'$.chat_kind') IS NULL AND json_extract(data,'$.issue_id') IS NULL AND json_extract(data,'$.session_id') IS NOT NULL))
             AND (?7 IS NULL OR ",run_at!()," >= ?7) AND (?8 IS NULL OR ",run_at!()," < ?8)
             ORDER BY ",run_at!()," DESC,id DESC LIMIT ?9"
        ))
        .bind(&filter.space_id)
        .bind(&filter.agent_id)
        .bind(&filter.issue_id)
        .bind(&filter.session_id)
        .bind(&filter.chat_id)
        .bind(&filter.chat_kind)
        .bind(&filter.from)
        .bind(&filter.until)
        .bind(filter.limit)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        rows.iter().map(|row| view(row)).collect()
    }

    async fn run(&mut self, id: &str) -> Result<String> {
        let (row, _) = one(self.conn(), "run", id).await?;
        view(&row)
    }

    async fn sessions(
        &mut self,
        space: &str,
        cursor: Option<&str>,
        worktree: Option<&str>,
        limit: i64,
    ) -> Result<Vec<SessionRecord>> {
        let rows: Vec<String> = sqlx::query_scalar("SELECT data FROM entities WHERE kind='session' AND parent=?1
            AND (?2 IS NULL OR id>?2) AND (?3 IS NULL OR json_extract(data,'$.worktree_id')=?3) ORDER BY id LIMIT ?4")
            .bind(space)
            .bind(cursor)
            .bind(worktree)
            .bind(limit)
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        rows.into_iter().map(session_record).collect()
    }

    async fn session(&mut self, id: &str) -> Result<SessionRecord> {
        let (data, _) = one(self.conn(), "session", id).await?;
        session_record(data)
    }

    async fn summary(&mut self, id: &str) -> Result<Summary> {
        let (messages, snippet, last_message_at): (i64, Option<String>, Option<String>) = sqlx::query_as(
            "WITH shown AS (SELECT seq,data FROM messages WHERE chat_id=? AND json_extract(data,'$.withdrawn') IS NOT 1)
             SELECT count(*),(SELECT (SELECT json_extract(part.value,'$.text') FROM json_each(shown.data,'$.parts') part WHERE json_extract(part.value,'$.type')!='quote' LIMIT 1) FROM shown ORDER BY seq DESC LIMIT 1),
             (SELECT json_extract(data,'$.created_at') FROM shown ORDER BY seq DESC LIMIT 1) FROM shown")
            .bind(id)
            .fetch_one(self.conn())
            .await
            .map_err(internal)?;
        let needs = sqlx::query_scalar("SELECT count(*) FROM entities WHERE kind='permission' AND parent=? AND json_extract(data,'$.state')='pending'")
            .bind(id)
            .fetch_one(self.conn())
            .await
            .map_err(internal)?;
        Ok(Summary {
            messages,
            snippet: snippet.map(|text| text.chars().take(240).collect()),
            last_message_at,
            needs,
            ..Summary::default()
        })
    }

    async fn add_session(&mut self, session: &NewSession) -> Result<String> {
        let title = if session.title.is_empty() {
            "New session"
        } else {
            &session.title
        };
        let mut data = json!({"id":session.id,"space_id":session.space_id,"mode":session.mode,
            "lead_agent_id":session.lead_agent_id,"worktree_id":null,"participants":session.participants,
            "goal_id":null,"updated_at":session.now,"title":title,"derived_title":session.title.is_empty(),
            "in_history":false});
        if let Some((worktree, source)) = &session.worktree {
            data["worktree_id"] = json!(worktree);
            data["source_id"] = json!(source);
        }
        if let Some(extra) = &session.extra {
            let extra: Value = parse(extra)?;
            for (key, value) in extra.as_object().into_iter().flatten() {
                data[key] = value.clone();
            }
        }
        put(
            self.conn(),
            "session",
            &session.space_id,
            &session.id,
            &data,
        )
        .await?;
        Ok(data.to_string())
    }

    async fn change_session(&mut self, id: &str, changes: &SessionChanges) -> Result<String> {
        let (data, _) = one(self.conn(), "session", id).await?;
        let mut data: Value = parse(&data)?;
        if let Some(lead) = &changes.lead_agent_id {
            data["lead_agent_id"] = json!(lead);
        }
        if let Some(title) = &changes.title {
            data["title"] = json!(title);
            data["derived_title"] = json!(false);
        }
        if let Some(flag) = changes.in_history {
            data["in_history"] = json!(flag);
        }
        if let Some(now) = &changes.updated_at {
            data["updated_at"] = json!(now);
        }
        let data = data.to_string();
        sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
            .bind(&data)
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(data)
    }

    async fn fork_session(
        &mut self,
        from: &str,
        message: &str,
        id: &str,
        title: &str,
        now: &str,
    ) -> Result<String> {
        let last: i64 = sqlx::query_scalar("SELECT seq FROM messages WHERE id=? AND chat_id=?")
            .bind(message)
            .bind(from)
            .fetch_optional(self.conn())
            .await
            .map_err(internal)?
            .ok_or_else(Error::not_found)?;
        let (source, _) = one(self.conn(), "session", from).await?;
        let source: Value = parse(&source)?;
        let space = field(&source, "space_id");
        let mut data = json!({"id":id,"space_id":space,"mode":source["mode"],"lead_agent_id":source["lead_agent_id"],
            "worktree_id":source["worktree_id"],"participants":source["participants"],"goal_id":null,"updated_at":now,
            "title":title,"derived_title":false,"in_history":false});
        // Named one by one: a link to other work on the source, such as a handoff, must not follow the copy.
        // The copy keeps the history, so it also keeps what that history already says about branches.
        for key in [
            "source_id",
            "model",
            "effort",
            "access",
            "branch_start",
            "branch_told",
            "branches_told",
        ] {
            if !source[key].is_null() {
                data[key] = source[key].clone();
            }
        }
        put(self.conn(), "session", space, id, &data).await?;
        let rows: Vec<String> =
            sqlx::query_scalar("SELECT data FROM messages WHERE chat_id=? AND seq<=? ORDER BY seq")
                .bind(from)
                .bind(last)
                .fetch_all(self.conn())
                .await
                .map_err(internal)?;
        for row in rows {
            let mut message: Value = parse(&row)?;
            if !fork_keeps(message["withdrawn"] == true, field(&message, "state")) {
                continue;
            }
            // A copied card would let the same proposal or permission be answered from two chats.
            if let Some(parts) = message["parts"].as_array_mut() {
                parts.retain(|part| part["type"] != "card");
                if parts.is_empty() {
                    continue;
                }
            }
            let copy = new_id("msg");
            let original = field(&message, "id").to_owned();
            message["id"] = json!(copy);
            message["session_id"] = json!(id);
            sqlx::query("INSERT INTO messages(id,chat_id,data) VALUES (?,?,?)")
                .bind(&copy)
                .bind(id)
                .bind(message.to_string())
                .execute(self.conn())
                .await
                .map_err(internal)?;
            sqlx::query("INSERT INTO attachments(message_id,group_index,path,data) SELECT ?,group_index,path,data FROM attachments WHERE message_id=?")
                .bind(&copy)
                .bind(original)
                .execute(self.conn())
                .await
                .map_err(internal)?;
        }
        Ok(data.to_string())
    }

    async fn keep_worktree(
        &mut self,
        source: &str,
        worktree: &PreparedWorktree,
    ) -> Result<(String, String)> {
        let new = match worktree {
            PreparedWorktree::Reuse(id) => {
                let (tree, _) = one(self.conn(), "worktree", id).await?;
                let tree: Value = parse(&tree)?;
                if tree["source_id"] != source
                    || tree["external"] == true
                    || tree["state"] != "active"
                {
                    return Err(Error::new(
                        Kind::OutsideSpace,
                        "Pick an active worktree from this repository",
                    ));
                }
                if !std::path::Path::new(field(&tree, "path")).is_dir() {
                    return Err(Error::new(
                        Kind::InvalidTransition,
                        "The worktree is no longer available",
                    ));
                }
                return Ok((field(&tree, "id").into(), source.into()));
            }
            PreparedWorktree::Checkout(tree) => {
                for row in all(self.conn(), "worktree", Some(source)).await? {
                    let item: Value = parse(&row)?;
                    if item["external"] == true
                        && item["path"] == tree.path.as_str()
                        && item["state"] == "active"
                    {
                        return Ok((field(&item, "id").into(), source.into()));
                    }
                }
                tree
            }
            PreparedWorktree::Branch(tree) | PreparedWorktree::Existing(tree) => tree,
        };
        put(self.conn(), "worktree", source, &new.id, new).await?;
        Ok((new.id.clone(), new.source_id.clone()))
    }

    fn new_session_id(&self) -> String {
        new_id("ses")
    }

    async fn chat_record(&mut self, kind: ChatKind, external: &str) -> Result<String> {
        let sql = match kind {
            ChatKind::Session => "SELECT data FROM entities WHERE kind = ? AND id = ?",
            _ => "SELECT data FROM entities WHERE kind = ? AND parent = ? LIMIT 1",
        };
        sqlx::query_scalar(sql)
            .bind(kind.name())
            .bind(external)
            .fetch_optional(self.conn())
            .await
            .map_err(internal)?
            .ok_or_else(Error::not_found)
    }

    async fn save_chat(&mut self, record: &Value) -> Result<()> {
        sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
            .bind(record.to_string())
            .bind(record["id"].as_str())
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn post(
        &mut self,
        chat: &ChatInfo,
        author: Value,
        parts: Value,
        state: &str,
    ) -> Result<Value> {
        let (conn, activity) = (&mut self.conn, &self.activity);
        write_message(conn, activity, chat, author, parts, state).await
    }

    async fn save_message(&mut self, message: &Value) -> Result<()> {
        save_message(self.conn(), message).await
    }

    async fn attach_parts(
        &mut self,
        chat: &str,
        message_id: &str,
        parts: &[Value],
    ) -> Result<bool> {
        let Some(mut msg) = message(self.conn(), message_id, Some(chat)).await? else {
            return Ok(false);
        };
        let mut current = msg["parts"].as_array().cloned().unwrap_or_default();
        application::chat::append_unique_parts(&mut current, parts);
        msg["parts"] = Value::Array(current);
        save_message(self.conn(), &msg).await?;
        Ok(true)
    }

    async fn attached_cards(&mut self, chat: &str, message_id: &str) -> Result<Vec<Value>> {
        let Some(msg) = message(self.conn(), message_id, Some(chat)).await? else {
            return Ok(vec![]);
        };
        Ok(msg["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|part| part["type"] == "card")
            .cloned()
            .collect())
    }

    async fn question_text(&mut self, id: &str) -> Result<Option<String>> {
        sqlx::query_scalar(
            "SELECT json_extract(data, '$.question') FROM entities WHERE kind = 'question' AND id = ?",
        )
        .bind(id)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)
    }

    async fn withdraw_message(&mut self, chat: &ChatInfo, message_id: &str) -> Result<()> {
        let Some(mut msg) = message(self.conn(), message_id, Some(&chat.id)).await? else {
            return Ok(());
        };
        if msg["withdrawn"] == true {
            return Ok(());
        }
        msg["withdrawn"] = json!(true);
        save_message(self.conn(), &msg).await?;
        emit(
            &mut self.conn,
            &self.activity,
            &chat.topic(),
            "message.completed",
            &msg,
        )
        .await?;
        Ok(())
    }

    async fn drop_old_pieces(&mut self) -> Result<()> {
        sqlx::query("DELETE FROM events WHERE type='message.delta' AND at < unixepoch()-3600")
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    fn new_run_id(&self) -> String {
        new_id("run")
    }

    async fn add_run(&mut self, parent: &str, run: &Run) -> Result<()> {
        // Not `put`: a second turn under one id must fail, not replace the record of the first.
        sqlx::query("INSERT INTO entities(id, kind, parent, data) VALUES (?, 'run', ?, ?)")
            .bind(&run.id)
            .bind(parent)
            .bind(serde_json::to_string(run).map_err(internal)?)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        // A new attempt on a failed handoff invalidates any waiting failure report.
        if run.issue_id.is_none() {
            sqlx::query(
                "DELETE FROM entities WHERE kind='task_report' AND
                 json_extract(data,'$.retry_chat')=?1 AND json_extract(data,'$.retry_agent')=?2",
            )
            .bind(parent)
            .bind(&run.agent_id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        }
        Ok(())
    }

    async fn save_run(&mut self, run: &Run) -> Result<()> {
        sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
            .bind(serde_json::to_string(run).map_err(internal)?)
            .bind(&run.id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn keep_total(
        &mut self,
        chat: &str,
        agent: &str,
        engine: &str,
        native: &str,
        total: i64,
    ) -> Result<()> {
        sqlx::query("UPDATE engine_sessions SET cumulative_cost=? WHERE chat_id=? AND agent_id=? AND engine_key=? AND native_id=?")
            .bind(total)
            .bind(chat)
            .bind(agent)
            .bind(engine)
            .bind(native)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn messages(
        &mut self,
        chat: &str,
        after: i64,
        limit: i64,
        latest: bool,
    ) -> Result<Vec<String>> {
        messages(self.conn(), chat, after, limit, latest).await
    }

    async fn search(&mut self, filter: &Search) -> Result<Vec<String>> {
        sqlx::query_scalar("SELECT s.data FROM entities s JOIN entities p ON s.parent=p.id
            WHERE s.kind='session' AND json_extract(p.data,'$.archived') IS NOT 1
            AND (?1 IS NULL OR s.parent=?1) AND (?2 IS NULL OR json_extract(s.data,'$.worktree_id')=?2)
            AND (instr(lower(json_extract(s.data,'$.title')),lower(?3))>0 OR EXISTS
            (SELECT 1 FROM messages m,json_each(m.data,'$.parts') part WHERE m.chat_id=s.id AND json_extract(m.data,'$.withdrawn') IS NOT 1 AND instr(lower(json_extract(part.value,'$.text')),lower(?3))>0))
            ORDER BY json_extract(s.data,'$.updated_at') DESC LIMIT ?4")
            .bind(&filter.space_id)
            .bind(&filter.worktree_id)
            .bind(&filter.text)
            .bind(filter.limit)
            .fetch_all(self.conn())
            .await
            .map_err(internal)
    }

    fn new_permission_id(&self) -> String {
        new_id("prm")
    }

    fn later(&self, seconds: i64) -> String {
        time(seconds)
    }

    async fn save_permission(&mut self, permission: &Permission) -> Result<()> {
        let (chat, id) = (&permission.session_id, &permission.id);
        let record = PermissionRecord::from(permission);
        put(self.conn(), "permission", chat, id, &record).await
    }

    async fn permission(&mut self, id: &str) -> Result<Permission> {
        let (data, _) = one(self.conn(), "permission", id).await?;
        Ok(parse::<PermissionRecord>(&data)?.into())
    }

    async fn permissions(&mut self, chat: Option<&str>) -> Result<Vec<Permission>> {
        all(self.conn(), "permission", chat)
            .await?
            .iter()
            .map(|data| parse::<PermissionRecord>(data).map(Into::into))
            .collect()
    }

    async fn rule_exists(&mut self, fingerprint: &str) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entities WHERE kind='rule' AND parent=?)")
            .bind(fingerprint)
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn add_rule(&mut self, rule: &Rule) -> Result<()> {
        let id = new_id("rul");
        let mut record = RuleRecord::from(rule);
        record.id = Some(id.clone());
        record.created_at = Some(time(0));
        put(self.conn(), "rule", &rule.fingerprint, &id, &record).await
    }

    async fn rules(&mut self) -> Result<Vec<StoredRule>> {
        all(self.conn(), "rule", None)
            .await?
            .iter()
            .map(|data| parse::<RuleRecord>(data).map(Into::into))
            .collect()
    }

    async fn remove_rule(&mut self, id: &str) -> Result<bool> {
        let found = one(self.conn(), "rule", id).await;
        match found {
            Ok(_) => {
                remove(self.conn(), "rule", id).await?;
                Ok(true)
            }
            Err(error) if error.kind == domain::Kind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn stored_access(&mut self, kind: ChatKind, id: &str) -> Result<Option<Option<Level>>> {
        match one(self.conn(), kind.name(), id).await {
            Ok((data, _)) => Ok(Some(super::access(&parse(&data)?))),
            Err(error) if error.kind == domain::Kind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn set_access(&mut self, kind: ChatKind, id: &str, level: Option<Level>) -> Result<()> {
        // Not a record laid over the stored one: clearing takes a key away.
        let (data, _) = one(self.conn(), kind.name(), id).await?;
        let mut data: Value = parse(&data)?;
        let fields = data.as_object_mut().ok_or_else(Error::internal)?;
        match level {
            Some(level) => fields.insert("access".into(), json!(level.name())),
            None => fields.remove("access"),
        };
        sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
            .bind(data.to_string())
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }
}

impl<C, A> Neighbours for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Host + SpaceHosts,
{
    async fn ensure(&mut self, kind: ChatKind, external: &str) -> Result<ChatInfo> {
        let data = ensure(&mut self.conn, &self.activity, kind, external).await?;
        Ok(info(kind, &data))
    }

    async fn find(&mut self, kind: ChatKind, external: &str) -> Result<Option<ChatInfo>> {
        let data = lookup(&mut self.conn, kind, external).await?;
        Ok(data.map(|data| info(kind, &data)))
    }

    async fn goal_chat(&mut self, goal: &str) -> Option<Option<(ChatKind, String)>> {
        self.activity.goal_chat(&mut self.conn, goal).await
    }

    async fn lead_engine(&mut self, chat: &ChatInfo) -> Result<String> {
        let external = match chat.kind {
            ChatKind::Agent => &chat.agent_id,
            _ => &chat.id,
        };
        let data = lookup(&mut self.conn, chat.kind, external)
            .await?
            .ok_or_else(Error::not_found)?;
        answering(
            self,
            &info(chat.kind, &data),
            field(&data, "lead_agent_id"),
            "",
        )
        .await?
        .into_iter()
        .next()
        .map(|agent| agent.engine_id)
        .ok_or_else(Error::not_found)
    }

    async fn agent(&mut self, id: &str) -> Result<AgentFacts> {
        Ok(agent_facts(&parse(
            &one(&mut self.conn, "agent", id).await?.0,
        )?))
    }

    async fn agents(&mut self) -> Result<Vec<AgentFacts>> {
        all(&mut self.conn, "agent", None)
            .await?
            .iter()
            .map(|row| Ok(agent_facts(&parse(row)?)))
            .collect()
    }

    async fn space_members(&mut self, space: &str) -> Result<(String, Vec<String>)> {
        let mut tx = Session::within(&mut self.conn, self.activity.clone());
        let (space, _) = spaces::get(&mut tx, space).await?;
        let members = space.agent_ids.into_iter().flatten().flatten().collect();
        Ok((space.lead_agent_id.unwrap_or_default(), members))
    }

    async fn space_lead(&mut self, space: &str) -> Result<String> {
        let mut tx = Session::within(&mut self.conn, self.activity.clone());
        let (space, _) = spaces::get(&mut tx, space).await?;
        Ok(space.lead_agent_id.unwrap_or_default())
    }

    async fn ensure_can_lead(&mut self, agent: &str) -> Result<()> {
        let mut tx = Session::within(&mut self.conn, self.activity.clone());
        spaces::ensure_can_lead(&mut tx, agent).await
    }

    async fn join_space(&mut self, space: &str, agent: &str) -> Result<Vec<String>> {
        let mut tx = Session::within(&mut self.conn, self.activity.clone());
        let (mut space, _) = spaces::get(&mut tx, space).await?;
        spaces::join(&mut tx, &mut space, agent).await?;
        Ok(space.agent_ids.into_iter().flatten().flatten().collect())
    }

    async fn repository(&mut self, space: &str, source: &str) -> Result<Repo> {
        let source = repository_of(&mut self.conn, space, source).await?;
        Ok(super::repo(&source))
    }

    async fn tree_at(&mut self, id: &str) -> Result<(String, String)> {
        let (tree, _) = tree(&mut self.conn, id).await?;
        Ok((field(&tree, "path").into(), field(&tree, "branch").into()))
    }

    async fn worktree_live(&mut self, id: &str) -> bool {
        matches!(tree(&mut self.conn, id).await, Ok((_, true)))
    }

    async fn worktree_usable(&mut self, id: &str) -> Result<bool> {
        let (tree, live) = tree(&mut self.conn, id).await?;
        Ok(tree["state"] == "active" && live)
    }
}

impl Stored for Event {
    fn topic(&self) -> String {
        match self {
            Self::AccessChanged { topic, .. }
            | Self::SessionCreated { topic, .. }
            | Self::SessionUpdated { topic, .. }
            | Self::PermissionRequested { topic, .. }
            | Self::PermissionResolved { topic, .. }
            | Self::Typing { topic, .. }
            | Self::MessageCompleted { topic, .. }
            | Self::RunChanged { topic, .. }
            | Self::ModelChanged { topic, .. } => topic.clone(),
            Self::AgentStatus { .. } => "node".into(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::AccessChanged { .. } => "chat.access_changed",
            Self::SessionCreated { .. } => "session.created",
            Self::SessionUpdated { .. } => "session.updated",
            Self::PermissionRequested { .. } => "permission.requested",
            Self::PermissionResolved { .. } => "permission.resolved",
            Self::Typing { .. } => "session.typing",
            Self::AgentStatus { .. } => "agent.status",
            Self::MessageCompleted { .. } => "message.completed",
            Self::RunChanged { .. } => "run.state_changed",
            Self::ModelChanged { .. } => "chat.model_changed",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::AccessChanged { access, .. } => json!({"level":access.level().name(),
                "source":access.source(),"default":access.default.name()}),
            Self::Typing { agent, on, .. } => {
                json!({"agent_id":agent,"verb":"Responding","on":on})
            }
            Self::AgentStatus { agent, status, on } => {
                let doing = if *on { "Responding" } else { "" };
                json!({"agent_id":agent,"status":status,"doing":doing})
            }
            Self::RunChanged {
                issue_id,
                run_id,
                to,
                space_id,
                goal_id,
                ..
            } => {
                let from = if to == "running" { "queued" } else { "running" };
                json!({"issue_id":issue_id,"run_id":run_id,"from":from,"to":to,
                    "space_id":space_id,"goal_id":goal_id})
            }
            Self::SessionCreated { data, .. }
            | Self::SessionUpdated { data, .. }
            | Self::MessageCompleted { data, .. }
            | Self::ModelChanged { data, .. } => serde_json::from_str(data).unwrap_or(Value::Null),
            Self::PermissionRequested { permission, .. } => {
                PermissionRecord::from(permission.as_ref()).shown()
            }
            Self::PermissionResolved {
                id,
                outcome,
                option_id,
                by,
                ..
            } => json!({"permission_id":id,"outcome":outcome,"option_id":option_id,"by":by}),
        }
    }
}
