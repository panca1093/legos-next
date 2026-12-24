//! The `/memory` routes and the memory tools of agents.

use application::memory::ports::Adapters;
use application::memory::{
    Caller, Edit, ListQuery, Memory, NewNote, Recalled, ScopeRef, TOP_K, Turn, Versioned, Write,
};
use axum::http::StatusCode;
use domain::memory::{Evidence, Included, Note, Source};
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{
    body, etag, field, if_match, json_response, put_header, query, required, snapshot,
};

type Answer = std::result::Result<Response, ApiError>;

/// `MemoryNote` of the contract.
#[derive(Serialize)]
pub struct NoteResponse<'a> {
    pub id: &'a str,
    pub scope: &'a str,
    pub scope_key: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub pinned: bool,
    pub uses: i64,
    pub saved_by: &'a str,
    pub state: &'a str,
    pub created_at: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'a Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<&'a Evidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promoted_from: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promoted_at: Option<&'a str>,
}

impl<'a> From<&'a Note> for NoteResponse<'a> {
    fn from(note: &'a Note) -> Self {
        // A promoted note no longer shows which chat and goal of the agent it came from.
        let private = note.promotion.is_none();
        Self {
            id: &note.id,
            scope: note.scope(),
            scope_key: &note.scope_key,
            title: &note.title,
            body: &note.body,
            pinned: note.pinned,
            uses: note.uses,
            saved_by: &note.saved_by,
            state: note.state.name(),
            created_at: &note.created_at,
            goal_id: note.goal_id.as_deref().filter(|_| private),
            source: note.source.as_ref().filter(|_| private),
            evidence: note.evidence.as_ref(),
            review: note.review.map(|review| review.name()),
            promoted_from: note.promotion.as_ref().map(|p| p.from.as_str()),
            promoted_at: note.promotion.as_ref().map(|p| p.at.as_str()),
        }
    }
}

fn shown(note: &Note) -> Value {
    json!(NoteResponse::from(note))
}

fn versioned(found: Versioned) -> Response {
    snapshot(shown(&found.note), found.head, Some(found.version))
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/memory", list::<A>);
    route.post("/memory", create::<A>);
    route.get("/memory/{id}", get::<A>);
    route.patch("/memory/{id}", patch::<A>);
    route.delete("/memory/{id}", delete::<A>);
    route.post("/memory/{id}/review", review::<A>);
    route.post("/memory/{id}/promote", promote::<A>);
}

async fn list<A: Adapters>(memory: Inject<Memory<A>>, req: Request) -> Answer {
    let scope = query(&req, "scope");
    let scope_id = query(&req, "scope_id").unwrap_or_default();
    let (notes, head) = memory
        .list(ListQuery {
            scope: scope.as_deref().map(|scope| ScopeRef {
                scope,
                id: &scope_id,
            }),
            text: query(&req, "q"),
            awaiting_review: query(&req, "review").as_deref() == Some("pending"),
            review_agent_id: query(&req, "review_agent_id"),
        })
        .await?;
    let items: Vec<Value> = notes.iter().map(shown).collect();
    Ok(snapshot(json!({"items":items}), head, None))
}

async fn create<A: Adapters>(memory: Inject<Memory<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let note = memory
        .create(NewNote {
            scope: ScopeRef {
                scope: field(&input, "scope"),
                id: field(&input, "scope_id"),
            },
            title: field(&input, "title"),
            body: field(&input, "body"),
            pinned: input["pinned"] == true,
        })
        .await?;
    let mut res = json_response(StatusCode::CREATED, shown(&note));
    put_header(&mut res, "etag", etag(1));
    Ok(res)
}

async fn get<A: Adapters>(
    memory: Inject<Memory<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(versioned(memory.get(&id).await?))
}

fn edit(input: &Value) -> Result<Edit> {
    let text = |key: &str| {
        input
            .get(key)
            .map(|value| value.as_str().map(str::to_owned).ok_or(()))
            .transpose()
    };
    let pinned = input.get("pinned").map(|value| value.as_bool().ok_or(()));
    match (text("title"), text("body"), pinned.transpose()) {
        (Ok(title), Ok(body), Ok(pinned)) => Ok(Edit {
            title,
            body,
            pinned,
        }),
        _ => Err(Error::new(
            Kind::Validation,
            "title and body must be strings and pinned a boolean",
        )),
    }
}

async fn patch<A: Adapters>(
    memory: Inject<Memory<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    Ok(versioned(
        memory.edit(&id, if_match(&req), edit(&input)).await?,
    ))
}

async fn review<A: Adapters>(
    memory: Inject<Memory<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let approve = match field(&body(&req)?, "decision") {
        "approve" => true,
        "reject" => false,
        _ => {
            return Err(Error::new(Kind::Validation, "decision must be approve or reject").into());
        }
    };
    Ok(versioned(memory.review(&id, approve).await?))
}

async fn promote<A: Adapters>(
    memory: Inject<Memory<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let space = required(&input, "space_id", 64)?;
    Ok(versioned(memory.promote(&id, space, if_match(&req)).await?))
}

async fn delete<A: Adapters>(
    memory: Inject<Memory<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    memory.delete(&id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The note writes and the learning state shown under an agent's answer.
pub fn activity(mut reading: Value, learning: &str, writes: &[Write]) -> Value {
    reading["learning"] = json!(learning);
    reading["writes"] = writes
        .iter()
        .map(|w| json!({"note_id":w.note_id,"scope_key":w.scope_key,"state":w.state.name()}))
        .collect();
    reading
}

/// The notes that went into the prompt, as shown under the answer.
pub fn included(notes: &[Included]) -> Vec<Value> {
    notes
        .iter()
        .map(|n| json!({"note_id":n.note_id,"scope_key":n.scope_key,"partial":n.partial}))
        .collect()
}

pub fn tools() -> Vec<Value> {
    vec![
        json!({"name":"memory_search","description":"Search memory notes visible to this agent.",
            "inputSchema":{"type":"object","required":["query"],"properties":{"query":{"type":"string"},"k":{"type":"integer"}}}}),
        json!({"name":"memory_save","description":"Save a durable lesson. Omitted scope means private agent memory. For space scope, cite a committed project file whose entire text matches the lesson or an owner message starting with Remember for this space: and the exact lesson. Verified space notes use a title derived from the verified text. Unverified space lessons require owner review. Goal notes stay pending until their goal is done.",
            "inputSchema":{"type":"object","required":["title","body"],"properties":{"title":{"type":"string"},"body":{"type":"string"},"scope":{"enum":["space","user","agent"]},"evidence":{"type":"object","properties":{"kind":{"enum":["project","owner"]},"reference":{"type":"string","description":"Repository-relative file for project evidence, or provenance to show during review"}}}}}}),
    ]
}

/// Runs a memory tool; `None` when the name is another tool's.
pub async fn call<A: Adapters>(
    memory: &Memory<A>,
    caller: &Caller<'_>,
    turn: &Turn,
    name: &str,
    args: &Value,
) -> Option<Result<Value>> {
    match name {
        "memory_search" => {
            let k = args["k"].as_u64().map_or(TOP_K, |k| k as usize);
            let found = memory
                .search(caller, required(args, "query", 4000), k)
                .await;
            Some(found.map(found_notes))
        }
        "memory_save" => {
            let evidence = &args["evidence"];
            let lesson = application::memory::Lesson {
                scope: args.get("scope").map(|scope| scope.as_str().unwrap_or("")),
                title: field(args, "title"),
                body: field(args, "body"),
                evidence_kind: field(evidence, "kind"),
                evidence_reference: field(evidence, "reference"),
            };
            Some(
                memory
                    .learn(caller, turn, lesson)
                    .await
                    .map(|kept| match kept.note {
                        Some((state, review)) => {
                            json!({"id":kept.id,"state":state.name(),"scope_key":kept.scope_key,
                        "review":review.map(|review| review.name())})
                        }
                        None => {
                            json!({"id":kept.id,"state":"unchanged","scope_key":kept.scope_key})
                        }
                    }),
            )
        }
        _ => None,
    }
}

fn found_notes(found: Recalled) -> Value {
    let items: Vec<Value> = found
        .notes
        .iter()
        .map(|n| json!({"id":n.id,"title":n.title,"body":n.body,"scope":n.scope_key}))
        .collect();
    json!({"items":items,"retrieval":found.retrieval})
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use domain::memory::{Promotion, Review, State};

    use super::*;

    /// The required and the listed properties of a schema, read by indentation.
    fn schema(name: &str) -> (BTreeSet<String>, BTreeSet<String>) {
        let text = include_str!("../../../../api/openapi.yaml");
        let block = text
            .split_once(&format!("\n    {name}:\n"))
            .expect("schema")
            .1;
        let block: Vec<&str> = block
            .lines()
            .take_while(|line| line.starts_with("      "))
            .collect();
        let required = block
            .iter()
            .find_map(|line| line.trim().strip_prefix("required: ["))
            .expect("required")
            .trim_end_matches(']')
            .split(", ")
            .map(str::to_owned)
            .collect();
        let properties = block
            .iter()
            .filter(|line| line.starts_with("        ") && !line.starts_with("         "))
            .map(|line| line.trim().split(':').next().unwrap().to_owned())
            .collect();
        (required, properties)
    }

    /// The properties of an object inside `MemoryNote`.
    fn inner(name: &str) -> BTreeSet<String> {
        let text = include_str!("../../../../api/openapi.yaml");
        let own: Vec<&str> = text
            .split_once("\n    MemoryNote:\n")
            .expect("schema")
            .1
            .lines()
            .skip_while(|line| !line.starts_with(&format!("        {name}:")))
            .enumerate()
            .take_while(|(n, line)| *n == 0 || line.starts_with("          "))
            .map(|(_, line)| line)
            .collect();
        let own = own.join(" ");
        let properties = own.split_once("properties:").expect("properties").1;
        let mut names: Vec<&str> = properties.split(": {type").collect();
        names.pop();
        names
            .iter()
            .map(|part| part.rsplit([' ', '{']).next().unwrap().to_owned())
            .collect()
    }

    fn inner_keys(note: &Note, name: &str) -> BTreeSet<String> {
        shown(note)[name]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }

    fn keys(note: &Note) -> BTreeSet<String> {
        shown(note).as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn a_note_answers_what_the_contract_lists() {
        let (required, properties) = schema("MemoryNote");
        let mut note = Note {
            id: "mem_1".into(),
            scope_key: "agent:a".into(),
            title: "t".into(),
            body: "b".into(),
            pinned: false,
            uses: 0,
            saved_by: "you".into(),
            state: State::Saved,
            created_at: "2026-12-01T00:00:00Z".into(),
            goal_id: None,
            source: None,
            evidence: None,
            review: None,
            promotion: None,
        };
        assert_eq!(keys(&note), required);

        note.goal_id = Some("gol_1".into());
        note.review = Some(Review::Approved);
        note.evidence = Some(Evidence {
            kind: "owner".into(),
            reference: "msg_1".into(),
        });
        note.source = Some(Source {
            chat_id: "ses_1".into(),
            chat_kind: "session".into(),
            turn_id: "trn_1".into(),
            agent_id: Some("a".into()),
            goal_id: Some("gol_1".into()),
        });
        assert_eq!(inner_keys(&note, "source"), inner("source"));
        assert_eq!(inner_keys(&note, "evidence"), inner("evidence"));
        let mut all = keys(&note);
        note.promotion = Some(Promotion {
            from: "agent:a".into(),
            at: "2026-12-02T00:00:00Z".into(),
            version: Some(1),
        });
        all.extend(keys(&note));
        assert_eq!(all, properties);
    }
}
