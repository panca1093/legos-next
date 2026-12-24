//! The routes of identity files, and the tool with which an agent proposes other rules.

use application::agents::ports::Adapters;
use application::agents::{Agents, Found, Refusal};
use axum::http::{HeaderMap, StatusCode};
use domain::agents::{Decision, Name, Proposal, check_hash};
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{ApiError, problem};
use crate::http::{body, field, json_response, put_header, required};

/// A refused change as an answer.
pub struct Refused(Refusal);

impl<E: Into<Refusal>> From<E> for Refused {
    fn from(error: E) -> Self {
        Self(error.into())
    }
}

/// The text and the current file of a change that came too late.
pub fn changed_on_disk(found: &Found) -> (&'static str, Value) {
    (
        "The identity file changed on disk",
        json!({"current":shown(found)}),
    )
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        match self.0 {
            Refusal::Error(error) => ApiError(error).into_response(),
            Refusal::ChangedOnDisk(found) => {
                let (detail, extra) = changed_on_disk(&found);
                problem(StatusCode::CONFLICT, "changed_on_disk", detail, Some(extra))
            }
        }
    }
}

type Answer = std::result::Result<Response, Refused>;

/// `AgentFile` of the contract.
#[derive(Serialize)]
pub struct FileResponse<'a> {
    pub name: &'a str,
    pub text: &'a str,
    pub hash: &'a str,
    pub truncated: bool,
    pub folder: &'a str,
}

fn shown(found: &Found) -> Value {
    json!(FileResponse {
        name: found.file.name.filename(),
        text: &found.file.text,
        hash: &found.file.hash,
        truncated: found.file.truncated(),
        folder: &found.folder,
    })
}

fn file(found: &Found) -> Response {
    let mut res = json_response(StatusCode::OK, shown(found));
    put_header(&mut res, "etag", format!("\"{}\"", found.file.hash));
    res
}

/// `InstructionProposal` of the contract.
#[derive(Serialize)]
pub struct ProposalResponse<'a> {
    pub id: &'a str,
    pub agent_id: &'a str,
    pub base_hash: &'a str,
    pub before: &'a str,
    pub text: &'a str,
    pub reason: &'a str,
    pub state: &'a str,
    pub created_at: &'a str,
}

fn proposal(proposal: &Proposal) -> Value {
    json!(ProposalResponse {
        id: &proposal.id,
        agent_id: &proposal.agent_id,
        base_hash: &proposal.base_hash,
        before: &proposal.before,
        text: &proposal.text,
        reason: &proposal.reason,
        state: proposal.state.name(),
        created_at: &proposal.created_at,
    })
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/agents/{id}/files/{name}", get_file::<A>);
    route.put("/agents/{id}/files/{name}", save_file::<A>);
    route.get("/agents/{id}/soul-template", soul_template::<A>);
    route.get("/agents/{id}/instruction-proposals", proposals::<A>);
    route.post(
        "/agents/{id}/instruction-proposals/{proposal}/approve",
        approve::<A>,
    );
    route.post(
        "/agents/{id}/instruction-proposals/{proposal}/reject",
        reject::<A>,
    );
}

/// The hash of the file that a change was made to, with or without the quotes of an ETag.
pub fn precondition(headers: &HeaderMap) -> Result<&str> {
    let hash = headers
        .get("if-match")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| {
            let detail = "If-Match must contain the file hash";
            Error::new(Kind::PreconditionRequired, detail)
        })?;
    let bare = hash
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'));
    check_hash(bare.unwrap_or(hash))
}

async fn soul_template<A: Adapters>(
    agents: Inject<Agents<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (role, text) = agents.soul_template(&id).await?;
    let data = json!({"role":role,"text":text});
    Ok(json_response(StatusCode::OK, data))
}

async fn get_file<A: Adapters>(
    agents: Inject<Agents<A>>,
    Params((id, name)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    Ok(file(&agents.file(&id, Name::parse(&name)?).await?))
}

async fn save_file<A: Adapters>(
    agents: Inject<Agents<A>>,
    Params((id, name)): Params<(String, String)>,
    req: Request,
) -> Answer {
    let name = Name::parse(&name)?;
    let data = body(&req)?;
    let text = name.check(data["text"].as_str())?;
    let expected = precondition(req.headers())?;
    Ok(file(&agents.save_file(&id, name, expected, text).await?))
}

async fn proposals<A: Adapters>(
    agents: Inject<Agents<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let found = agents.proposals(&id).await?;
    let data = found.iter().map(proposal).collect();
    Ok(json_response(StatusCode::OK, data))
}

async fn approve<A: Adapters>(
    agents: Inject<Agents<A>>,
    Params((id, of)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    let decided = agents.decide(&id, &of, Decision::Approved).await?;
    Ok(json_response(StatusCode::OK, proposal(&decided)))
}

async fn reject<A: Adapters>(
    agents: Inject<Agents<A>>,
    Params((id, of)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    let decided = agents.decide(&id, &of, Decision::Rejected).await?;
    Ok(json_response(StatusCode::OK, proposal(&decided)))
}

pub fn tool() -> Value {
    json!({"name":"instructions_propose","description":"Propose a change to your AGENTS.md working rules. The owner reviews the changes and the reason. Use the full new text and base_hash from the AGENTS.md prompt block. Proposals cannot change SOUL.md.",
        "inputSchema":{"type":"object","properties":{"text":{"type":"string","maxLength":8000},"base_hash":{"type":"string"},"reason":{"type":"string","maxLength":1000}},"required":["text","base_hash","reason"],"additionalProperties":false}})
}

/// Runs the tool for an agent.
pub async fn propose<A: Adapters>(
    agents: &Agents<A>,
    agent: &str,
    input: &Value,
) -> std::result::Result<Value, Refusal> {
    let known = |key: &String| matches!(key.as_str(), "text" | "base_hash" | "reason");
    if !input.as_object().is_some_and(|args| args.keys().all(known)) {
        let detail = "Only AGENTS.md changes can be proposed";
        return Err(Error::new(Kind::Validation, detail).into());
    }
    let reason = required(input, "reason", 1000)?;
    let text = Name::Instructions.check(input["text"].as_str())?;
    let base = field(input, "base_hash");
    Ok(proposal(&agents.propose(agent, text, base, reason).await?))
}

#[cfg(test)]
mod tests {
    use domain::agents::File;

    use super::*;
    use crate::contract::{keys, listed};

    #[test]
    fn files_and_proposals_have_the_fields_of_the_contract() {
        let found = Found {
            file: File {
                name: Name::Soul,
                text: String::new(),
                hash: String::new(),
            },
            folder: String::new(),
        };
        let asked = Proposal {
            id: String::new(),
            agent_id: String::new(),
            base_hash: String::new(),
            before: String::new(),
            text: String::new(),
            reason: String::new(),
            state: Decision::Pending,
            created_at: String::new(),
        };
        assert_eq!(keys(shown(&found)), listed(&["\n    AgentFile:\n"]));
        assert_eq!(
            keys(proposal(&asked)),
            listed(&["\n    InstructionProposal:\n"])
        );
    }
}
