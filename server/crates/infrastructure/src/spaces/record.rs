//! Agents, spaces, sources and worktrees as they are stored, which is also what clients get.

use domain::spaces::{Agent, Given, Ids, Source, Space, What, Worktree};
use serde_json::{Value, json};

use crate::db::new_id;

const AGENT_FIELDS: &[&str] = &[
    "name",
    "role",
    "title",
    "reports_to",
    "soul",
    "skills",
    "memory_on",
    "access",
    "engine_id",
    "space_ids",
    "can_lead",
    "can_delegate",
    "can_receive",
    "budget_monthly_usd",
    "color",
    "character",
];

const SPACE_FIELDS: &[&str] = &[
    "name",
    "icon",
    "description",
    "color",
    "agent_ids",
    "lead_agent_id",
    "budget_monthly_usd",
];

/// Takes over the fields of a request that a client may set.
fn pick(data: &mut Value, input: &Value, keys: &[&str]) {
    for key in keys {
        if let Some(value) = input.get(key) {
            data[*key] = value.clone();
        }
    }
}

fn text(data: &Value, key: &str) -> Given<String> {
    match data.get(key) {
        None => Given::Absent,
        Some(Value::Null) => Given::Null,
        Some(Value::String(text)) => Given::Is(text.clone()),
        Some(_) => Given::Other,
    }
}

fn flag(data: &Value, key: &str) -> Given<bool> {
    match data.get(key) {
        None => Given::Absent,
        Some(Value::Null) => Given::Null,
        Some(Value::Bool(value)) => Given::Is(*value),
        Some(_) => Given::Other,
    }
}

fn ids(data: &Value, key: &str) -> Ids {
    let ids = data[key].as_array()?;
    Some(
        ids.iter()
            .map(|id| id.as_str().map(str::to_owned))
            .collect(),
    )
}

fn plain(data: &Value, key: &str) -> String {
    data[key].as_str().unwrap_or_default().to_owned()
}

pub fn agent(raw: Value) -> Agent<Value> {
    Agent {
        id: plain(&raw, "id"),
        name: text(&raw, "name"),
        character: text(&raw, "character"),
        role: text(&raw, "role"),
        title: text(&raw, "title"),
        access: text(&raw, "access"),
        engine_id: text(&raw, "engine_id"),
        reports_to: text(&raw, "reports_to"),
        can_lead: flag(&raw, "can_lead"),
        can_delegate: flag(&raw, "can_delegate"),
        can_receive: flag(&raw, "can_receive"),
        memory_on: flag(&raw, "memory_on"),
        space_ids: ids(&raw, "space_ids"),
        archived_managers: ids(&raw, "archived_managers")
            .into_iter()
            .flatten()
            .flatten()
            .collect(),
        implicit_engine: text(&raw, "implicit_engine"),
        archived: raw["archived"] == true,
        skills: raw["skills"].to_string(),
        raw,
    }
}

fn put_text(data: &mut Value, key: &str, now: &Given<String>, before: &Given<String>) {
    if now != before {
        data[key] = json!(now.text());
    }
}

fn put_ids(data: &mut Value, key: &str, now: &Ids, before: &Ids) {
    if now != before {
        data[key] = json!(now);
    }
}

/// The stored record with what a use case changed, and nothing else touched.
pub fn agent_data(agent: &Agent<Value>) -> Value {
    let before = self::agent(agent.raw.clone());
    let mut data = agent.raw.clone();
    for (key, now, was) in [
        ("name", &agent.name, &before.name),
        ("character", &agent.character, &before.character),
        ("title", &agent.title, &before.title),
        ("reports_to", &agent.reports_to, &before.reports_to),
        (
            "implicit_engine",
            &agent.implicit_engine,
            &before.implicit_engine,
        ),
    ] {
        put_text(&mut data, key, now, was);
    }
    put_ids(&mut data, "space_ids", &agent.space_ids, &before.space_ids);
    if agent.archived != before.archived {
        data["archived"] = json!(agent.archived);
    }
    if agent.archived_managers != before.archived_managers {
        if agent.archived_managers.is_empty() {
            if let Some(data) = data.as_object_mut() {
                data.remove("archived_managers");
            }
        } else {
            data["archived_managers"] = json!(agent.archived_managers);
        }
    }
    data
}

fn new_record(prefix: &str, defaults: Value) -> Value {
    let mut data = defaults;
    data["id"] = json!(new_id(prefix));
    data
}

fn agent_defaults() -> Value {
    new_record(
        "agt",
        json!({"role":"lead","title":"","reports_to":"human","access":"edits","skills":[],
            "memory_on":true,"can_lead":true,"can_receive":true,"space_ids":[],"created_at":crate::db::now()}),
    )
}

pub fn new_agent(input: &Value) -> Agent<Value> {
    let mut data = agent_defaults();
    pick(&mut data, input, AGENT_FIELDS);
    agent(data)
}

pub fn new_engine_agent(name: &str, engine: &str) -> Agent<Value> {
    let mut data = agent_defaults();
    data["name"] = json!(name);
    data["engine_id"] = json!(engine);
    data["implicit_engine"] = json!(engine);
    agent(data)
}

pub fn changed_agent(before: &Agent<Value>, input: &Value) -> Agent<Value> {
    let mut data = agent_data(before);
    pick(&mut data, input, AGENT_FIELDS);
    agent(data)
}

/// A space as a request describes it: a lead that is no text is none.
fn requested(mut data: Value) -> Space<Value> {
    data["lead_agent_id"] = json!(data["lead_agent_id"].as_str());
    space(data)
}

pub fn space(raw: Value) -> Space<Value> {
    Space {
        id: plain(&raw, "id"),
        name: text(&raw, "name"),
        description: text(&raw, "description"),
        color: text(&raw, "color"),
        agent_ids: ids(&raw, "agent_ids"),
        lead_agent_id: raw["lead_agent_id"].as_str().map(str::to_owned),
        archived: raw["archived"] == true,
        raw,
    }
}

pub fn space_data(space: &Space<Value>) -> Value {
    let before = self::space(space.raw.clone());
    let mut data = space.raw.clone();
    put_ids(&mut data, "agent_ids", &space.agent_ids, &before.agent_ids);
    if space.lead_agent_id != before.lead_agent_id {
        data["lead_agent_id"] = json!(space.lead_agent_id);
    }
    if space.archived != before.archived {
        data["archived"] = json!(space.archived);
    }
    data
}

pub fn new_space(input: &Value) -> Space<Value> {
    let mut data = new_record(
        "spc",
        json!({"icon":"","description":"","color":"teal","agent_ids":[],"lead_agent_id":null}),
    );
    pick(&mut data, input, SPACE_FIELDS);
    requested(data)
}

pub fn changed_space(before: &Space<Value>, input: &Value) -> Space<Value> {
    let mut data = space_data(before);
    pick(&mut data, input, SPACE_FIELDS);
    requested(data)
}

pub fn source(raw: Value) -> Source<Value> {
    Source {
        id: plain(&raw, "id"),
        space_id: plain(&raw, "space_id"),
        kind: plain(&raw, "kind"),
        path: plain(&raw, "path"),
        raw,
    }
}

pub fn new_source(space: &str, name: &str, what: &What) -> Value {
    let (kind, fields) = match what {
        What::Repo(repo) => ("repo", json!(repo)),
        What::Folder(path) => ("folder", json!({"path":path})),
        What::Doc(path) => ("doc", json!({"path":path})),
        What::Link(url) => ("link", json!({"url":url})),
    };
    let mut data = new_record("src", json!({"kind":kind,"name":name,"space_id":space}));
    for (key, value) in fields.as_object().into_iter().flatten() {
        data[key] = value.clone();
    }
    data
}

pub fn worktree(raw: Value) -> Worktree {
    Worktree {
        id: plain(&raw, "id"),
        source_id: plain(&raw, "source_id"),
        goal_id: raw["goal_id"].as_str().map(str::to_owned),
        branch: plain(&raw, "branch"),
        path: plain(&raw, "path"),
        base_sha: plain(&raw, "base_sha"),
        external: raw["external"] == true,
        created_branch: raw["created_branch"] == true,
        active: raw["state"] == "active",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_written_over_a_record() {
        let stored = json!({"id":"agt_1","name":7,"from_later":1,"archived_managers":["agt_2"]});
        let mut agent = agent(stored.clone());
        assert_eq!(agent_data(&agent), stored);
        agent.reports_to = Given::Is("human".into());
        agent.archived_managers.clear();
        assert_eq!(
            agent_data(&agent),
            json!({"id":"agt_1","name":7,"from_later":1,"reports_to":"human"})
        );
    }
}
