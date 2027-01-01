//! Whether a proposed plan can be carried out in its space.

use crate::{Error, Kind, Result};

pub const TYPES: &[&str] = &["code", "doc", "research", "decision", "ops", "data"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriteriaMode {
    Required,
    Optional,
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::PlanInvalid, detail)
}

/// Acceptance criteria for a proposed task, reusing the draft bounds (1-12 non-empty items).
pub fn criteria<'a>(items: impl Iterator<Item = &'a str>) -> Result<Vec<String>> {
    super::draft::criteria(items).map_err(|_| {
        invalid("done_criteria needs 1-12 non-empty items describing when the task is done")
    })
}

/// Pi talks to Studio's tools only over stdio, so it cannot report a review.
pub fn can_review(engine_id: &str) -> bool {
    engine_id != "eng_pi"
}

pub struct Member<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub engine_id: &'a str,
    /// Whether the space lists this agent.
    pub in_space: bool,
}

/// The id of the agent a plan names, by id or by name.
pub fn agent<'a>(roster: &[Member<'a>], name: &str, reviews: bool) -> Result<&'a str> {
    let found = roster
        .iter()
        .find(|agent| agent.id == name || agent.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| invalid(format!("unknown agent {name:?}")))?;
    if !found.in_space {
        return Err(invalid(format!(
            "agent {name:?} is not allowed in this space"
        )));
    }
    if reviews && !can_review(found.engine_id) {
        return Err(invalid(format!(
            "agent {name:?} runs on an engine without MCP over HTTP and cannot review"
        )));
    }
    Ok(found.id)
}

pub struct Check<'a> {
    pub kind: &'a str,
    pub run: &'a str,
    pub url: &'a str,
    /// The reviewer a review check names; empty when it names none.
    pub agent: &'a str,
}

pub struct Issue<'a> {
    pub key: &'a str,
    pub kind: &'a str,
    pub agent: &'a str,
    /// The repository it names, by id or name; empty when it names none.
    pub source: &'a str,
    pub blocked_by: Vec<String>,
}

pub struct Proposal<'a> {
    pub title: &'a str,
    pub minutes: i64,
    pub tokens: i64,
    pub kind: &'a str,
    pub done_criteria: Vec<&'a str>,
    pub criteria_mode: CriteriaMode,
    pub checks: Vec<Check<'a>>,
    pub issues: Vec<Issue<'a>>,
}

/// What an issue of an accepted plan works with.
#[derive(Debug, PartialEq, Eq)]
pub struct Assigned<'a> {
    pub agent_id: &'a str,
    pub kind: &'static str,
    pub source_id: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan<'a> {
    pub kind: String,
    pub done_criteria: Vec<String>,
    pub issues: Vec<Assigned<'a>>,
}

/// The rules of a plan that hold before it says who does it and where.
pub fn check_size(title: &str, issues: usize, minutes: i64, tokens: i64) -> Result<()> {
    if title.is_empty() || title.chars().count() > 200 || issues == 0 {
        return Err(invalid("a plan needs a title and at least one issue"));
    }
    if !super::goal::limit_in_range("minutes", minutes)
        || !super::goal::limit_in_range("tokens", tokens)
    {
        return Err(invalid(
            "limits out of range: minutes 1-1440, tokens 1-10000000",
        ));
    }
    Ok(())
}

pub fn check_kind(check: &Check) -> Result<()> {
    match check.kind {
        "command" if check.run.trim().is_empty() => Err(invalid(
            "a command check needs spec.run, the shell command to run",
        )),
        "http" if check.url.is_empty() => Err(invalid("an http check needs spec.url")),
        "command" | "http" | "review" => Ok(()),
        kind => Err(invalid(format!("unknown check kind {kind:?}"))),
    }
}

pub fn plan_type(wanted: &str, edits: bool) -> &str {
    match wanted {
        wanted if TYPES.contains(&wanted) => wanted,
        _ if edits => "code",
        _ => "research",
    }
}

/// `repos` are the repositories of the space, each with its id and name.
pub fn check<'a>(
    proposal: &Proposal,
    roster: &[Member<'a>],
    repos: &[(&'a str, &str)],
) -> Result<Plan<'a>> {
    check_size(
        proposal.title,
        proposal.issues.len(),
        proposal.minutes,
        proposal.tokens,
    )?;
    let done_criteria = match proposal.criteria_mode {
        CriteriaMode::Required => criteria(proposal.done_criteria.iter().copied())?,
        CriteriaMode::Optional if proposal.done_criteria.is_empty() => vec![],
        CriteriaMode::Optional => criteria(proposal.done_criteria.iter().copied())?,
    };
    for check in &proposal.checks {
        check_kind(check)?;
        if check.kind == "review" && !check.agent.is_empty() {
            agent(roster, check.agent, true)?;
        }
    }
    let mut issues: Vec<Assigned> = vec![];
    let mut edited = None;
    for (at, issue) in proposal.issues.iter().enumerate() {
        let key = issue.key;
        if key.is_empty() || proposal.issues[..at].iter().any(|seen| seen.key == key) {
            return Err(invalid(format!(
                "issue keys must be unique and non-empty ({key:?})"
            )));
        }
        let kind = match issue.kind {
            "" | "edit" => "edit",
            "review" => "review",
            "read" => "read",
            kind => return Err(invalid(format!("issue {key}: unknown kind {kind:?}"))),
        };
        let agent_id = agent(roster, issue.agent, kind == "review")?;
        let wanted = issue.source;
        let source = repos
            .iter()
            .find(|(id, name)| *id == wanted || *name == wanted)
            .or_else(|| {
                (wanted.is_empty() && kind == "edit" && repos.len() == 1).then(|| &repos[0])
            });
        if !wanted.is_empty() && source.is_none() {
            return Err(Error::new(
                Kind::OutsideSpace,
                format!("issue {key}: {wanted:?} is not a repo source in this space"),
            ));
        }
        let source_id = source.map(|(id, _)| *id).filter(|id| !id.is_empty());
        if kind == "edit" {
            let Some(id) = source_id else {
                return Err(invalid(format!(
                    "issue {key}: an edit issue needs a repo source"
                )));
            };
            if edited.is_some_and(|edited| edited != id) {
                return Err(invalid("edit issues may change only one repo"));
            }
            edited = Some(id);
        }
        issues.push(Assigned {
            agent_id,
            kind,
            source_id,
        });
    }
    graph(&proposal.issues, &issues)?;
    if edited.is_none() && proposal.checks.iter().any(|check| check.kind != "review") {
        return Err(invalid(
            "command and http checks need an edit issue; a goal without a candidate has none",
        ));
    }
    Ok(Plan {
        kind: plan_type(proposal.kind, edited.is_some()).to_owned(),
        done_criteria,
        issues,
    })
}

/// Dependencies must exist, must not cycle, and a review issue must need every edit issue.
fn graph(planned: &[Issue], assigned: &[Assigned]) -> Result<()> {
    let needs = |key: &str| {
        planned
            .iter()
            .find(|issue| issue.key == key)
            .map(|issue| issue.blocked_by.clone())
    };
    let mut reach: Vec<Vec<String>> = vec![];
    for issue in planned {
        let mut seen: Vec<String> = vec![];
        let mut stack = issue.blocked_by.clone();
        while let Some(next) = stack.pop() {
            let Some(deps) = needs(&next) else {
                return Err(invalid(format!(
                    "issue {} needs unknown issue {next:?}",
                    issue.key
                )));
            };
            if next == issue.key {
                return Err(invalid(format!("needs form a cycle through {}", issue.key)));
            }
            if !seen.contains(&next) {
                seen.push(next);
                stack.extend(deps);
            }
        }
        reach.push(seen);
    }
    for ((review, _), seen) in planned
        .iter()
        .zip(assigned)
        .zip(&reach)
        .filter(|((_, to), _)| to.kind == "review")
    {
        for (edit, _) in planned
            .iter()
            .zip(assigned)
            .filter(|(_, to)| to.kind == "edit")
        {
            if !seen.iter().any(|key| key == edit.key) {
                return Err(invalid(format!(
                    "review issue {} must need editing issue {}",
                    review.key, edit.key
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
