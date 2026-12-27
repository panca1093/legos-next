//! When a server may stop, and what the caller must have agreed to first.

use crate::{Error, Kind, Result};

/// What a stop would end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Running {
    pub turns: usize,
    pub goals: usize,
    pub terminals: usize,
}

/// What the caller said may end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Agreed {
    pub work: bool,
    pub terminals: bool,
}

pub fn may_stop(running: Running, agreed: Agreed) -> Result<()> {
    let works = running.turns + running.goals > 0;
    if (works && !agreed.work) || (running.terminals > 0 && !agreed.terminals) {
        return Err(Error::new(
            Kind::ConfirmationRequired,
            "Work or terminals are still running",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn work_and_terminals_end_only_when_the_caller_agreed_to_each() {
        let running = |turns, goals, terminals| Running {
            turns,
            goals,
            terminals,
        };
        for (name, running, work, terminals, allowed) in [
            ("nothing runs", running(0, 0, 0), false, false, true),
            ("a turn", running(1, 0, 0), false, true, false),
            (
                "a goal between two turns",
                running(0, 1, 0),
                false,
                true,
                false,
            ),
            ("a terminal", running(0, 0, 1), true, false, false),
            (
                "waiting for work, terminals agreed",
                running(0, 0, 2),
                false,
                true,
                true,
            ),
            (
                "work agreed, terminals not",
                running(1, 1, 1),
                true,
                false,
                false,
            ),
            ("both agreed", running(2, 1, 3), true, true, true),
        ] {
            let answer = may_stop(running, Agreed { work, terminals });
            let kind = answer.err().map(|error| error.kind);
            let want = (!allowed).then_some(Kind::ConfirmationRequired);
            assert_eq!(kind, want, "{name}");
        }
    }
}
