//! Agents, spaces, their sources, worktrees and terminals: the data and its rules.

use std::collections::HashSet;

use serde::Serialize;

use crate::{Error, Kind, Result};

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

/// What a stored or sent field holds. Records of agents and spaces are not all typed, and a
/// change may only touch the fields that it names, so a field is read as what it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Given<T> {
    #[default]
    Absent,
    Null,
    Is(T),
    /// Something of another type.
    Other,
}

impl Given<String> {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Is(text) => Some(text),
            _ => None,
        }
    }

    /// The text, trimmed, of 1 to `max` characters.
    pub fn required(&self, key: &str, max: usize) -> Result<&str> {
        self.text()
            .map(str::trim)
            .filter(|v| !v.is_empty() && v.chars().count() <= max)
            .ok_or_else(|| invalid(format!("{key} must contain 1–{max} characters")))
    }
}

/// A list of ids. `None` is something that is not a list, an inner `None` something that is not text.
pub type Ids = Option<Vec<Option<String>>>;

pub fn names(ids: &Ids, id: &str) -> bool {
    ids.iter().flatten().flatten().any(|other| other == id)
}

/// The ids of two lists, each once, in order.
pub fn both<'a>(now: &'a Ids, before: &'a Ids) -> std::collections::BTreeSet<&'a str> {
    now.iter()
        .chain(before)
        .flatten()
        .filter_map(Option::as_deref)
        .collect()
}

/// An agent, with the record it was read from.
#[derive(Debug, Clone, PartialEq)]
pub struct Agent<R> {
    pub id: String,
    pub name: Given<String>,
    pub character: Given<String>,
    pub role: Given<String>,
    pub title: Given<String>,
    pub access: Given<String>,
    pub engine_id: Given<String>,
    pub reports_to: Given<String>,
    pub can_lead: Given<bool>,
    pub can_delegate: Given<bool>,
    pub can_receive: Given<bool>,
    pub memory_on: Given<bool>,
    pub space_ids: Ids,
    /// The managers this one reported to before they were archived, the first one first.
    pub archived_managers: Vec<String>,
    /// The engine whose direct chats this agent backs.
    pub implicit_engine: Given<String>,
    pub archived: bool,
    /// The skills as stored, only to see whether they changed.
    pub skills: String,
    pub raw: R,
}

impl<R> Agent<R> {
    pub fn leads(&self) -> bool {
        self.can_lead == Given::Is(true)
    }

    /// `human` or the id of the manager, as written.
    pub fn manager(&self) -> &str {
        match self.reports_to.text() {
            None | Some("") => "human",
            Some(manager) => manager,
        }
    }

    /// Checks everything that needs nothing else, and returns the engine it is on.
    /// `budget` is the check of the amount, which the caller knows how to read.
    pub fn check(&mut self, budget: Result<()>) -> Result<String> {
        self.name.required("name", 40)?;
        check_character(&self.character)?;
        budget?;
        self.role.required("role", 48)?;
        match &self.title {
            Given::Absent => {}
            Given::Null => self.title = Given::Is(String::new()),
            Given::Is(text) if text.chars().count() > 80 => {
                return Err(invalid("title must contain at most 80 characters"));
            }
            Given::Is(_) => {}
            Given::Other => return Err(invalid("title must be a string")),
        }
        if !matches!(self.access.text(), Some("edits" | "commands" | "none")) {
            return Err(invalid("Unknown agent access"));
        }
        for (flag, value) in [
            ("can_lead", &self.can_lead),
            ("can_delegate", &self.can_delegate),
            ("can_receive", &self.can_receive),
            ("memory_on", &self.memory_on),
        ] {
            if *value == Given::Other {
                return Err(invalid(format!("{flag} must be a boolean")));
            }
        }
        Ok(self.engine_id.required("engine_id", 60)?.to_owned())
    }

    /// The manager to start from, trimmed, or why it is none.
    pub fn check_manager(&mut self) -> Result<String> {
        let refused = || {
            Error::new(
                Kind::Unprocessable,
                "reports_to must be \"human\" or an agent ID",
            )
        };
        let manager = match &self.reports_to {
            Given::Absent | Given::Null => "human",
            Given::Is(manager) => manager.trim(),
            Given::Other => return Err(refused()),
        };
        if manager.is_empty() {
            return Err(refused());
        }
        let manager = manager.to_owned();
        self.reports_to = Given::Is(manager.clone());
        Ok(manager)
    }
}

pub fn check_character(character: &Given<String>) -> Result<()> {
    match character {
        Given::Absent | Given::Null => Ok(()),
        Given::Is(c) if matches!(c.as_str(), "mechanic" | "planner" | "flyer" | "maker") => Ok(()),
        _ => Err(invalid(
            "character must be mechanic, planner, flyer or maker",
        )),
    }
}

/// A chain of managers that comes back to where it began.
pub fn circle(seen: &mut HashSet<String>, manager: &str) -> Result<()> {
    if !seen.insert(manager.to_owned()) {
        return Err(Error::new(
            Kind::Unprocessable,
            "reports_to would create a cycle",
        ));
    }
    Ok(())
}

const EMBLEM_COLORS: &[&str] = &["teal", "blue", "indigo", "orange", "slate"];

/// A space, with the record it was read from.
#[derive(Debug, Clone, PartialEq)]
pub struct Space<R> {
    pub id: String,
    pub name: Given<String>,
    pub description: Given<String>,
    pub color: Given<String>,
    pub agent_ids: Ids,
    pub lead_agent_id: Option<String>,
    pub archived: bool,
    pub raw: R,
}

impl<R> Space<R> {
    pub fn check(&self, budget: Result<()>) -> Result<()> {
        self.name.required("name", 64)?;
        if self
            .description
            .text()
            .is_some_and(|text| text.chars().count() > 280)
        {
            return Err(invalid("description is limited to 280 characters"));
        }
        if self
            .color
            .text()
            .is_some_and(|color| !EMBLEM_COLORS.contains(&color))
        {
            return Err(invalid("color must be teal, blue, indigo, orange or slate"));
        }
        budget
    }
}

/// The lead of the members, in their order, each with whether it may lead: the one asked for,
/// else the first one.
pub fn pick_lead(members: &[(String, bool)], wanted: Option<&str>) -> Result<Option<String>> {
    let able = || members.iter().filter(|(_, leads)| *leads).map(|(id, _)| id);
    let lead = able()
        .find(|id| wanted == Some(id.as_str()))
        .or_else(|| able().next())
        .cloned();
    if wanted.is_some() && lead.as_deref() != wanted {
        return Err(invalid("Lead agent must be in this space and able to lead"));
    }
    Ok(lead)
}

/// A repository on this machine, as it is stored in a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repo {
    pub path: String,
    pub base_branch: String,
    pub remote_url: Option<String>,
}

/// What a new source is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Repo(Repo),
    Folder(String),
    Doc(String),
    Link(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Source<R> {
    pub id: String,
    pub space_id: String,
    pub kind: String,
    pub path: String,
    pub raw: R,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Worktree {
    pub id: String,
    pub source_id: String,
    pub goal_id: Option<String>,
    pub branch: String,
    pub path: String,
    pub base_sha: String,
    /// A checkout the owner made, which Studio only looks at.
    pub external: bool,
    pub created_branch: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Folder {
    pub name: String,
    pub is_repo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DirListing {
    pub path: String,
    pub parent: Option<String>,
    pub is_repo: bool,
    pub entries: Vec<Folder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffFile {
    pub path: String,
    pub change: String,
    pub added: usize,
    pub removed: usize,
    pub patch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diff {
    pub base: String,
    pub branch_changed: bool,
    pub added: usize,
    pub removed: usize,
    pub files: Vec<DiffFile>,
}

/// A relative path below the top of a worktree, that does not go into `.git`.
pub fn valid_path(path: &str) -> bool {
    !path.contains(['\\', '\0'])
        && (!cfg!(windows) || !path.contains(':'))
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git"))
}

pub fn dimension(value: Option<u64>, key: &str) -> Result<u16> {
    value
        .filter(|n| (1..=1000).contains(n))
        .map(|n| n as u16)
        .ok_or_else(|| invalid(format!("{key} must be between 1 and 1000")))
}

/// A terminal in the list, with what is true of it at this moment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpenTerminal {
    #[serde(flatten)]
    pub terminal: Terminal,
    /// The command that runs, also in the background. Absent when the shell only waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The device that opened it. Absent when it has ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Terminal {
    pub id: String,
    pub space_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    pub cwd: String,
    pub shell: String,
    pub title: String,
    pub cols: u16,
    pub rows: u16,
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub created_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lead_is_the_one_asked_for_else_the_first_who_may() {
        let members = [
            ("a".to_owned(), false),
            ("b".to_owned(), true),
            ("c".to_owned(), true),
        ];
        assert_eq!(pick_lead(&members, None).unwrap().as_deref(), Some("b"));
        assert_eq!(
            pick_lead(&members, Some("c")).unwrap().as_deref(),
            Some("c")
        );
        assert!(pick_lead(&members, Some("a")).is_err());
        assert!(pick_lead(&members, Some("z")).is_err());
        assert_eq!(pick_lead(&[], None).unwrap(), None);
    }

    #[test]
    fn a_path_stays_inside_the_worktree() {
        for bad in [
            "", "..", "a/../b", "./a", "a//b", "/a", ".git", "a/.GIT/x", "a\\b",
        ] {
            assert!(!valid_path(bad), "{bad}");
        }
        assert!(valid_path("src/main.rs"));
        assert!(valid_path(".github/x"));
    }
}
