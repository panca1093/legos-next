//! MCP servers and skills: who may use them.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use crate::{Error, Kind, Result};

pub mod catalog;
pub mod delivery;
pub mod servers;
pub mod sign_in;
pub mod skills;

/// The harnesses a scope may name.
pub const HARNESSES: [&str; 8] = [
    "claude",
    "codex",
    "gemini",
    "antigravity",
    "pi",
    "opencode",
    "kimi",
    "copilot",
];

/// What Studio recorded for one entry it wrote into a harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owned {
    pub file: String,
    pub key: String,
    pub hash: String,
}

/// How Studio's entry in one harness stands.
#[derive(Debug, Clone, Serialize)]
pub struct HarnessState {
    pub harness: &'static str,
    pub enabled: bool,
    pub status: &'static str,
}

impl HarnessState {
    /// `current` asks the harness whether the entry is as Studio wrote it; `None` when it cannot tell.
    pub fn of(
        harness: &'static str,
        supported: bool,
        enabled: bool,
        available: bool,
        current: impl FnOnce() -> Option<bool>,
    ) -> Self {
        let status = if !supported {
            "unsupported"
        } else if !enabled {
            "off"
        } else {
            match current() {
                Some(false) => "drift",
                Some(true) if available => "synced",
                Some(true) | None => "unavailable",
            }
        };
        Self {
            harness,
            enabled,
            status,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Harnesses {
    All,
    Only(Vec<String>),
    /// A form this version does not know: it allows no harness.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub harnesses: Harnesses,
    /// What an agent is told apart from the harnesses: `include` or `exclude`.
    pub agents: BTreeMap<String, String>,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            harnesses: Harnesses::All,
            agents: BTreeMap::new(),
        }
    }
}

impl Serialize for Harnesses {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::All => serializer.serialize_str("all"),
            Self::Only(list) => list.serialize(serializer),
            // It allows no harness, and is shown as that.
            Self::Unknown => <[String]>::serialize(&[], serializer),
        }
    }
}

impl Serialize for Scope {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Scope", 2)?;
        out.serialize_field("harnesses", &self.harnesses)?;
        out.serialize_field("agents", &self.agents)?;
        out.end()
    }
}

impl Scope {
    /// Nobody gets it but the agents named here.
    pub fn of_agent(agent: Option<&str>) -> Self {
        let agents = agent.map(|agent| (agent.to_owned(), "include".to_owned()));
        Self {
            harnesses: Harnesses::Only(vec![]),
            agents: agents.into_iter().collect(),
        }
    }

    pub fn of_harness(harness: &str) -> Self {
        Self {
            harnesses: Harnesses::Only(vec![harness.into()]),
            agents: BTreeMap::new(),
        }
    }

    /// An explicit agent override wins; otherwise the harness selection decides.
    pub fn allows(&self, harness: Option<&str>, agent: &str) -> bool {
        match self.agents.get(agent).map(String::as_str) {
            Some("include") => return true,
            Some("exclude") => return false,
            _ => {}
        }
        match &self.harnesses {
            Harnesses::All => true,
            Harnesses::Only(list) => harness.is_some_and(|h| list.iter().any(|item| item == h)),
            Harnesses::Unknown => false,
        }
    }

    /// Refuses a harness that does not exist or is named twice, and an override of another kind.
    pub fn check(&self) -> Result<()> {
        if let Harnesses::Only(list) = &self.harnesses {
            for (at, name) in list.iter().enumerate() {
                if !HARNESSES.contains(&name.as_str()) || list[..at].contains(name) {
                    return Err(invalid(format!("Unknown or repeated harness: {name}")));
                }
            }
        }
        self.check_agents()
    }

    pub fn check_agents(&self) -> Result<()> {
        if self
            .agents
            .iter()
            .any(|(id, mode)| id.is_empty() || !matches!(mode.as_str(), "include" | "exclude"))
        {
            return Err(invalid("agent overrides must be include or exclude"));
        }
        Ok(())
    }
}

pub fn bad_scope() -> Error {
    invalid("scope needs harnesses (all or a list) and agents overrides")
}

pub fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

pub fn conflict(detail: impl Into<String>) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}
