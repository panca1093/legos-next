//! The work interfaces on one SQLite connection.

use std::ops::DerefMut;

use application::work::ports::{Event, PacketFilter, Records, Recovery, Table};
use domain::chat::Attachment;
use domain::ops::Waiting;
use domain::{Error, Result};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use crate::chat::attachments;
use crate::db::{Session, all, internal, new_id, one};
use crate::events::Stored;

fn kind(table: Table) -> &'static str {
    match table {
        Table::Goal => "goal",
        Table::Issue => "issue",
        Table::LookWait => "look_wait",
        Table::Check => "check",
        Table::Comment => "comment",
        Table::Routine => "routine",
        Table::Space => "space",
        Table::Agent => "agent",
        Table::Session => "session",
        Table::Source => "source",
        Table::Worktree => "worktree",
        Table::Memory => "memory",
        Table::Home => "home",
        Table::Draft => "draft",
        Table::AgentChat => "agent_chat",
        Table::Handoff => "handoff",
        Table::Report => "task_report",
        Table::Question => "question",
        Table::Budget => "budget",
        Table::Permission => "permission",
        Table::ArchivedAgent => "archived_agent",
    }
}

fn parse(data: &str) -> Result<Value> {
    serde_json::from_str(data).map_err(internal)
}

fn parsed(rows: Vec<String>) -> Result<Vec<Value>> {
    rows.iter().map(|data| parse(data)).collect()
}

fn text<'a>(record: &'a Value, key: &str) -> &'a str {
    record[key].as_str().unwrap_or("")
}

impl Stored for Event {
    fn topic(&self) -> String {
        self.topic.clone()
    }

    fn kind(&self) -> &'static str {
        self.name
    }

    fn payload(&self) -> Value {
        self.data.clone()
    }
}

impl<C, A> Records for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn list(&mut self, table: Table, parent: Option<&str>) -> Result<Vec<Value>> {
        parsed(all(self.conn(), kind(table), parent).await?)
    }

    async fn get(&mut self, table: Table, id: &str) -> Result<(Value, i64)> {
        let (data, version) = one(self.conn(), kind(table), id).await?;
        Ok((parse(&data)?, version))
    }

    async fn add(&mut self, table: Table, parent: &str, record: &Value) -> Result<()> {
        sqlx::query("INSERT INTO entities(id, kind, parent, data) VALUES (?, ?, ?, ?)")
            .bind(record["id"].as_str())
            .bind(kind(table))
            .bind(parent)
            .bind(record.to_string())
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn save(&mut self, record: &Value) -> Result<()> {
        sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
            .bind(record.to_string())
            .bind(record["id"].as_str())
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn remove(&mut self, table: Table, id: &str) -> Result<bool> {
        let done = sqlx::query("DELETE FROM entities WHERE id = ? AND kind = ?")
            .bind(id)
            .bind(kind(table))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(done.rows_affected() > 0)
    }

    fn new_id(&self, prefix: &str) -> String {
        new_id(prefix)
    }

    async fn replay(&mut self, device: &str, key: &str) -> Result<Option<(String, String)>> {
        sqlx::query_as(
            "SELECT path,response FROM idempotency WHERE device_id = ? AND key = ? AND expires_at > unixepoch()",
        )
        .bind(device)
        .bind(key)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)
    }

    async fn remember(&mut self, device: &str, key: &str, path: &str, answer: &str) -> Result<()> {
        sqlx::query("INSERT OR IGNORE INTO idempotency VALUES (?,?,?,?,?,unixepoch()+86400)")
            .bind(device)
            .bind(key)
            .bind(path)
            .bind("")
            .bind(answer)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn clear_plan(&mut self, goal: &str) -> Result<()> {
        sqlx::query("DELETE FROM entities WHERE kind IN ('issue','check') AND parent=?")
            .bind(goal)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn move_goal(&mut self, goal: &str, space: &str) -> Result<()> {
        sqlx::query("UPDATE entities SET parent=? WHERE kind='goal' AND id=?")
            .bind(space)
            .bind(goal)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn keep_files(&mut self, goal: &str, first: usize, files: Vec<Attachment>) -> Result<()> {
        let message = json!({"id":goal,"chat_id":goal,"author":{"kind":"user"},"state":"completed","parts":[]});
        sqlx::query("INSERT OR IGNORE INTO messages(id,chat_id,data) VALUES (?1,?1,?2)")
            .bind(goal)
            .bind(message.to_string())
            .execute(self.conn())
            .await
            .map_err(internal)?;
        attachments::save(self.conn(), goal, first, files).await
    }

    async fn file(&mut self, owner: &str, index: i64) -> Result<Option<Vec<u8>>> {
        sqlx::query_scalar("SELECT data FROM attachments WHERE message_id=? AND group_index=?")
            .bind(owner)
            .bind(index)
            .fetch_optional(self.conn())
            .await
            .map_err(internal)
    }

    async fn stored_message(&mut self, id: &str) -> Result<Value> {
        crate::chat::message(self.conn(), id, None)
            .await?
            .ok_or_else(Error::not_found)
    }

    async fn drop_file(&mut self, goal: &str, index: i64) -> Result<()> {
        sqlx::query("DELETE FROM attachments WHERE message_id=? AND group_index=?")
            .bind(goal)
            .bind(index)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn queued_message(&mut self, chat: &str) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM messages WHERE chat_id = ? AND json_extract(data,'$.state')='queued')")
            .bind(chat)
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn has_messages(&mut self, chat: &str) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM messages WHERE chat_id = ?)")
            .bind(chat)
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn issue_runs(&mut self, issue: &str) -> Result<Vec<Value>> {
        let rows = parsed(all(self.conn(), "run", Some(issue)).await?)?;
        Ok(rows.into_iter().map(crate::chat::runs::run_view).collect())
    }

    async fn queue(&mut self, waiting: &Waiting) -> Result<()> {
        crate::ops::wait(self.conn(), waiting).await
    }

    async fn lacks_mcp(&mut self, engine: &str) -> Result<bool> {
        let probe: Option<String> =
            sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
                .bind(engine)
                .fetch_optional(self.conn())
                .await
                .map_err(internal)?;
        Ok(probe
            .and_then(|probe| serde_json::from_str::<Value>(&probe).ok())
            .is_some_and(|probe| probe["mcp_http"] == false))
    }

    async fn repair_after_restart(&mut self) -> Result<Recovery> {
        const WHY: &str = "interrupted by a daemon restart";
        // A job without a turn that goes on.
        const LOST: &str = "kind='issue' AND json_extract(data,'$.status') IN ('in_progress','in_review') AND COALESCE(json_extract(data,'$.run_id'),'') NOT IN (SELECT json_extract(data,'$.run_id') FROM running_turns)";
        const GOES_ON: &str = "kind='goal' AND json_extract(data,'$.status')='running' AND json_extract(data,'$.phase') IS NOT 'blocked' AND json_extract(data,'$.paused') IS NOT 1 AND NOT EXISTS (SELECT 1 FROM entities waiting WHERE waiting.kind='budget_wait' AND waiting.parent=entities.id)";
        // A job that the owner stopped for a message was to run again, whatever became of its engine.
        let stopped = format!(
            "UPDATE entities SET data=json_set(data,'$.status','todo','$.wake_reason','message','$.report',NULL) WHERE {LOST} AND json_extract(data,'$.stopped_run')=json_extract(data,'$.run_id') AND parent IN (SELECT id FROM entities WHERE kind='goal' AND json_extract(data,'$.status')='running')"
        );
        let lost_leads = format!(
            "UPDATE entities SET data=json_set(data,'$.status','done','$.reason','{WHY}') WHERE {LOST} AND json_extract(data,'$.look')=1 RETURNING data"
        );
        let lost_looks = parsed(
            sqlx::query_scalar(sqlx::AssertSqlSafe(lost_leads.as_str()))
                .fetch_all(self.conn())
                .await
                .map_err(internal)?,
        )?;
        sqlx::query(sqlx::AssertSqlSafe(stopped.as_str()))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        let lost_goals = format!("SELECT parent FROM entities WHERE {LOST}");
        let blocked = format!(
            "UPDATE entities SET data=json_set(data,'$.phase','blocked','$.cause','interrupted','$.reason','{WHY}') WHERE {GOES_ON} AND id IN ({lost_goals}) RETURNING data"
        );
        let stopped = parsed(
            sqlx::query_scalar(sqlx::AssertSqlSafe(blocked.as_str()))
                .fetch_all(self.conn())
                .await
                .map_err(internal)?,
        )?;
        let statements = [
            format!(
                "UPDATE entities SET data=json_set(data,'$.state','failed','$.evidence','{WHY}') WHERE kind='check' AND json_extract(data,'$.state')='running' AND parent IN ({lost_goals})"
            ),
            // Any other check runs again. A review goes on with its turn.
            "UPDATE entities SET data=json_set(data,'$.state','pending') WHERE kind='check' AND json_extract(data,'$.state')='running' AND COALESCE(json_extract(data,'$.budget_issue_id'),'') NOT IN (SELECT json_extract(data,'$.chat.id') FROM running_turns)".to_owned(),
            format!(
                "UPDATE entities SET data=json_set(data,'$.status','blocked','$.cause','failed','$.reason','{WHY}') WHERE {LOST}"
            ),
            "UPDATE entities SET data=json_set(data,'$.state','failed') WHERE kind='run' AND json_extract(data,'$.state')='running' AND id NOT IN (SELECT json_extract(data,'$.run_id') FROM running_turns)".to_owned(),
            format!(
                "UPDATE entities SET data=json_set(data,'$.delivery.state','failed','$.delivery.error','{WHY}') WHERE kind='goal' AND json_extract(data,'$.delivery.state')='pending'"
            ),
        ];
        for statement in &statements {
            sqlx::query(sqlx::AssertSqlSafe(statement.as_str()))
                .execute(self.conn())
                .await
                .map_err(internal)?;
        }
        let interrupted = format!(
            "UPDATE entities SET data=json_set(data,'$.status','failed','$.error','{WHY}') WHERE kind='handoff' AND json_extract(data,'$.state')='accepted' AND json_extract(data,'$.status')='working' AND id NOT IN (SELECT COALESCE(json_extract(data,'$.chat.handoff_id'),'') FROM running_turns) AND NOT EXISTS (SELECT 1 FROM entities waiting WHERE waiting.kind='question' AND waiting.parent=json_extract(entities.data,'$.session_id') AND json_extract(waiting.data,'$.agent_id')=json_extract(entities.data,'$.agent.id') AND json_extract(waiting.data,'$.state')='pending') RETURNING data"
        );
        let lost: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(interrupted.as_str()))
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        for handoff in parsed(lost)? {
            application::work::reports::handoff(self, &handoff, "failed").await?;
        }
        // A job still at work has a turn that goes on: its goal is driven when that is over.
        let goals = format!(
            "SELECT id FROM entities WHERE {GOES_ON} AND id NOT IN (SELECT parent FROM entities WHERE kind='issue' AND json_extract(data,'$.look') IS NOT 1 AND json_extract(data,'$.status') IN ('in_progress','in_review'))"
        );
        let resume = sqlx::query_scalar(sqlx::AssertSqlSafe(goals.as_str()))
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        Ok(Recovery {
            resume,
            stopped,
            lost_looks,
        })
    }

    async fn cancel_checks(&mut self, goal: &str) -> Result<()> {
        sqlx::query("UPDATE entities SET data=json_set(data,'$.state','cancelled') WHERE kind='check' AND parent=? AND json_extract(data,'$.state') IN ('pending','running')")
            .bind(goal)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn fire(&mut self, routine: &str, at: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE entities
             SET data = json_set(data, '$.last_run_at', ?1)
             WHERE id = ?2 AND kind = 'routine' AND COALESCE(json_extract(data, '$.last_run_at'), '') < ?1",
        )
        .bind(at)
        .bind(routine)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(done.rows_affected() > 0)
    }

    async fn log_routine(
        &mut self,
        space: &str,
        actor: &str,
        action: &str,
        routine: &str,
        data: &Value,
    ) -> Result<()> {
        crate::ops::append(
            self.conn(),
            space,
            actor,
            action,
            "routine",
            routine,
            Some(data),
        )
        .await
    }

    async fn packets(&mut self, filter: &PacketFilter) -> Result<Vec<(i64, Value)>> {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT seq, data FROM packets
             WHERE (?1 IS NULL OR space_id = ?1)
               AND (?2 IS NULL OR goal_id = ?2)
               AND (?3 IS NULL OR from_agent_id = ?3 OR to_agent_id = ?3)
               AND (?4 IS NULL OR type = ?4)
               AND (?5 IS NULL OR status = ?5)
               AND (?6 IS NULL OR seq < ?6)
             ORDER BY seq DESC
             LIMIT ?7",
        )
        .bind(&filter.space_id)
        .bind(&filter.goal_id)
        .bind(&filter.agent_id)
        .bind(&filter.kind)
        .bind(&filter.status)
        .bind(filter.cursor)
        .bind(filter.limit + 1)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        rows.into_iter()
            .map(|(seq, data)| Ok((seq, parse(&data)?)))
            .collect()
    }

    async fn packet(&mut self, id: &str) -> Result<Value> {
        let data: String = sqlx::query_scalar("SELECT data FROM packets WHERE id = ?")
            .bind(id)
            .fetch_optional(self.conn())
            .await
            .map_err(internal)?
            .ok_or_else(Error::not_found)?;
        parse(&data)
    }

    async fn add_packet(&mut self, packet: &Value) -> Result<()> {
        sqlx::query(
            "INSERT INTO packets (id, type, from_kind, from_agent_id, to_kind, to_agent_id, goal_id, space_id, status, created_at, updated_at, data)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(text(packet, "id"))
        .bind(text(packet, "type"))
        .bind(text(&packet["from"], "kind"))
        .bind(packet["from"]["agent_id"].as_str())
        .bind(text(&packet["to"], "kind"))
        .bind(packet["to"]["agent_id"].as_str())
        .bind(text(packet, "goal_id"))
        .bind(text(packet, "space_id"))
        .bind(text(packet, "status"))
        .bind(text(packet, "created_at"))
        .bind(text(packet, "updated_at"))
        .bind(packet.to_string())
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn save_packet(&mut self, packet: &Value) -> Result<()> {
        sqlx::query("UPDATE packets SET status = ?, updated_at = ?, data = ? WHERE id = ?")
            .bind(text(packet, "status"))
            .bind(text(packet, "updated_at"))
            .bind(packet.to_string())
            .bind(text(packet, "id"))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn waiting_for_user(&mut self, goal: &str) -> Result<Vec<String>> {
        sqlx::query_scalar(
            "SELECT id FROM packets WHERE goal_id = ? AND to_kind = 'human' AND status = 'awaiting'",
        )
        .bind(goal)
        .fetch_all(self.conn())
        .await
        .map_err(internal)
    }

    async fn asked_of_user(&mut self) -> Result<Vec<Value>> {
        let rows = sqlx::query_scalar(
            "SELECT p.data FROM packets p
             JOIN entities g ON g.id = p.goal_id AND g.kind = 'goal'
             WHERE p.to_kind = 'human' AND p.status = 'awaiting'
               AND json_extract(g.data, '$.status') = 'running'
             ORDER BY p.seq ASC",
        )
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        parsed(rows)
    }

    async fn packets_to(&mut self, goal: &str, agent: &str) -> Result<Vec<Value>> {
        let rows = sqlx::query_scalar(
            "SELECT data FROM packets WHERE goal_id = ? AND to_kind = 'agent' AND to_agent_id = ? ORDER BY seq ASC",
        )
        .bind(goal)
        .bind(agent)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        parsed(rows)
    }

    async fn escalations(&mut self, goal: &str) -> Result<Vec<Value>> {
        let rows = sqlx::query_scalar(
            "SELECT data FROM packets WHERE goal_id = ? AND type = 'ESCALATE_APPROVAL' ORDER BY seq ASC",
        )
        .bind(goal)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        parsed(rows)
    }
}
