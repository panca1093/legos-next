//! Who may take over work in a new session.

use crate::{Error, Kind, Result};

pub struct Taker<'a> {
    pub name: &'a str,
    pub is_the_sender: bool,
    pub refuses_work: bool,
    pub can_lead: bool,
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

pub fn agent(taker: &Taker) -> Result<()> {
    let name = taker.name;
    if taker.is_the_sender {
        return Err(invalid(
            "An agent cannot hand off to itself. Pick another agent or engine",
        ));
    }
    if taker.refuses_work {
        return Err(invalid(format!(
            "Agent {name} cannot receive work. Pick another agent"
        )));
    }
    if !taker.can_lead {
        return Err(invalid(format!(
            "Agent {name} cannot lead a session. Pick an agent that can lead"
        )));
    }
    Ok(())
}

pub fn engine(name: &str, installed: bool, plan_mode: bool, read_only: bool) -> Result<()> {
    if !installed {
        return Err(Error::new(
            Kind::InvalidTransition,
            format!("Engine {name} is not installed. Pick an installed engine"),
        ));
    }
    if plan_mode && !read_only {
        return Err(invalid(format!(
            "This chat is in plan mode and {name} cannot enforce read-only. Pick another engine"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taker_is_another_agent_that_receives_and_leads() {
        const ABLE: Taker = Taker {
            name: "Lee",
            is_the_sender: false,
            refuses_work: false,
            can_lead: true,
        };
        assert!(agent(&ABLE).is_ok());
        for (taker, want) in [
            (
                Taker {
                    is_the_sender: true,
                    ..ABLE
                },
                "cannot hand off to itself",
            ),
            (
                Taker {
                    refuses_work: true,
                    ..ABLE
                },
                "Lee cannot receive work",
            ),
            (
                Taker {
                    can_lead: false,
                    ..ABLE
                },
                "Lee cannot lead a session",
            ),
        ] {
            assert!(agent(&taker).unwrap_err().detail.contains(want), "{want}");
        }
        assert!(engine("E", true, false, false).is_ok());
        assert!(engine("E", true, true, true).is_ok());
        assert_eq!(
            engine("E", false, false, true).unwrap_err().kind,
            Kind::InvalidTransition
        );
        assert_eq!(
            engine("E", true, true, false).unwrap_err().kind,
            Kind::Validation
        );
    }
}
