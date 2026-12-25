//! Routines: goals that start by the clock.

use domain::work::cron;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::goals::Read;
use super::ports::{Adapters, Records, Table};
use super::{Tx, Work, create, open_space, text};
use crate::ports::{Changes, Database, Moment, Transaction};
use crate::require_version;

fn allowed(space: &Value, agent: &Value) -> bool {
    fn ids(list: &Value) -> Option<Vec<&str>> {
        list.as_array()
            .map(|ids| ids.iter().filter_map(Value::as_str).collect())
    }
    cron::routine_may_use(
        text(space, "id"),
        text(agent, "id"),
        ids(&agent["space_ids"]).as_deref(),
        ids(&space["agent_ids"]).as_deref(),
    )
}

/// Checks a routine and hands its chat to its agent.
async fn checked(tx: &mut impl Records, mut routine: Value) -> Result<Value> {
    let title = text(&routine, "title").trim().to_owned();
    let brief = text(&routine, "brief").to_owned();
    cron::routine_text(&title, &brief)?;
    cron::parse(text(&routine, "cron"))?;
    let agent_id = text(&routine, "agent_id").to_owned();
    let (agent, _) = tx
        .get(Table::Agent, &agent_id)
        .await
        .map_err(|_| Error::new(Kind::Validation, "agent_id must identify an existing agent"))?;
    let space = open_space(tx, text(&routine, "space_id")).await?;
    if !allowed(&space, &agent) {
        return Err(Error::new(
            Kind::Validation,
            "agent_id must identify an agent allowed in this space",
        ));
    }
    let session_id = text(&routine, "session_id").to_owned();
    if !session_id.is_empty() {
        let (mut session, _) = tx.get(Table::Session, &session_id).await?;
        session["lead_agent_id"] = json!(agent_id);
        session["participants"] = json!([agent_id]);
        tx.save(&session).await?;
    }
    if !routine["enabled"].is_boolean() {
        routine["enabled"] = json!(true);
    }
    routine["title"] = json!(title);
    routine["brief"] = json!(brief);
    Ok(routine)
}

impl<A: Adapters> Work<A> {
    pub async fn routines(&self, space: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        open_space(&mut tx, space).await?;
        Ok((tx.list(Table::Routine, Some(space)).await?, head))
    }

    /// A routine, the newest event and its version.
    pub async fn routine(&self, id: &str) -> Result<(Value, i64, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let (routine, version) = tx.get(Table::Routine, id).await?;
        Ok((routine, head, version))
    }

    /// A new routine with a chat of its own.
    pub async fn create_routine(&self, space_id: &str, input: &Value) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (space, _) = tx.get(Table::Space, space_id).await?;
        if space["archived"] == true {
            return Err(Error::new(Kind::InvalidTransition, "Space is archived"));
        }
        let id = tx.new_id("rtn");
        let routine = json!({
            "id": id, "space_id": space_id, "agent_id": input["agent_id"], "title": input["title"],
            "brief": input["brief"].as_str().unwrap_or(""), "cron": input["cron"],
            "enabled": input["enabled"], "last_run_at": null, "created_at": tx.now(),
        });
        let mut routine = checked(&mut tx, routine).await?;
        let session_id = tx.new_id("ses");
        routine["session_id"] = json!(session_id);
        let session = json!({
            "id": session_id, "space_id": space_id, "title": routine["title"], "mode": "none",
            "lead_agent_id": routine["agent_id"], "worktree_id": null,
            "participants": [routine["agent_id"]], "busy": false, "updated_at": tx.now(),
        });
        tx.add(Table::Session, space_id, &session).await?;
        tx.add(Table::Routine, space_id, &routine).await?;
        let data = json!({"name": routine["title"]});
        tx.log_routine(space_id, "you", "routine.created", &id, &data)
            .await?;
        tx.commit().await?;
        Ok(routine)
    }

    /// A routine after the change, the newest event and its new version.
    pub async fn change_routine(
        &self,
        id: &str,
        expected: Option<i64>,
        input: &Value,
    ) -> Result<(Value, i64, i64)> {
        let mut tx = self.db.begin().await?;
        let (mut routine, version) = tx.get(Table::Routine, id).await?;
        require_version(expected, version)?;
        for key in ["agent_id", "title", "brief", "cron", "enabled"] {
            if let Some(value) = input.get(key) {
                routine[key] = value.clone();
            }
        }
        let routine = checked(&mut tx, routine).await?;
        tx.save(&routine).await?;
        let head = tx.head().await?;
        tx.commit().await?;
        Ok((routine, head, version + 1))
    }

    pub async fn delete_routine(&self, id: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        if !tx.remove(Table::Routine, id).await? {
            return Err(Error::not_found());
        }
        tx.commit().await
    }

    /// Fires the routines that are due at this time, and hands each new goal to `started`.
    pub async fn fire_routines(
        &self,
        at: &str,
        due: impl Fn(&cron::CronSpec) -> bool + Send,
        started: impl Fn(String) + Send,
    ) -> Result<()> {
        let routines = {
            let mut tx = self.db.read().await?;
            tx.list(Table::Routine, None).await?
        };
        for routine in routines {
            if routine["enabled"] != true
                || !cron::parse(text(&routine, "cron")).is_ok_and(|spec| due(&spec))
            {
                continue;
            }
            // One routine that fails does not keep the others from running.
            if let Ok(Some(goal)) = self.fire(&routine, at).await {
                self.changes.notify();
                started(goal);
            }
        }
        Ok(())
    }

    async fn fire(&self, routine: &Value, at: &str) -> Result<Option<String>> {
        let mut tx: Tx<A> = self.db.begin().await?;
        let space_id = text(routine, "space_id");
        let id = text(routine, "id");
        let Ok(space) = open_space(&mut tx, space_id).await else {
            return Ok(None);
        };
        let Ok((agent, _)) = tx.get(Table::Agent, text(routine, "agent_id")).await else {
            return Ok(None);
        };
        if !allowed(&space, &agent) || !tx.fire(id, at).await? {
            return Ok(None);
        }
        let (goal_id, issue_id) = create::routine_goal(&mut tx, routine).await?;
        let data = json!({"goal_id": goal_id, "issue_id": issue_id});
        tx.log_routine(space_id, "daemon", "routine.fired", id, &data)
            .await?;
        tx.commit().await?;
        Ok(Some(goal_id))
    }
}
