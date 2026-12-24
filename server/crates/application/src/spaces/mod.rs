//! Agents, spaces, their sources and worktrees, and the terminals in them.

pub mod agents;
pub mod ports;
pub mod sources;
pub mod spaces;
pub mod terminals;

use domain::spaces::Agent;
use domain::{Error, Kind, Result};

use ports::Adapters;

pub struct Spaces<A: Adapters> {
    pub db: A::Db,
    pub node: A::Node,
    pub files: A::Files,
    pub repos: A::Repos,
    pub shells: A::Shells,
    pub devices: A::Devices,
}

/// What a read is told apart from the records: the number of the newest event.
pub struct Snapshot<T> {
    pub data: T,
    pub head: i64,
}

fn conflict(detail: &str) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

fn no_record<R>(found: Result<(Agent<R>, i64)>) -> Result<Option<Agent<R>>> {
    match found {
        Ok((agent, _)) => Ok(Some(agent)),
        Err(error) if error.kind == Kind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
