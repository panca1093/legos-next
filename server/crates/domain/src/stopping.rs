//! When a server may stop, and what the caller must have seen first.

use crate::{Error, Kind, Result};

/// What a stop would end, by id.
#[derive(Clone, Debug, Default)]
pub struct Running {
    pub turns: Vec<String>,
    pub goals: Vec<String>,
    pub terminals: Vec<String>,
}

impl Running {
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.turns.iter().chain(&self.goals).chain(&self.terminals)
    }
}

/// What the caller said may end: the things the owner was shown, and maybe every terminal.
#[derive(Clone, Debug, Default)]
pub struct Agreed {
    pub ids: Vec<String>,
    pub terminals: bool,
}

pub fn may_stop(running: &Running, agreed: &Agreed) -> Result<()> {
    let unseen = |id: &String| {
        !agreed.ids.contains(id) && !(agreed.terminals && running.terminals.contains(id))
    };
    if running.ids().any(unseen) {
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

    fn list(ids: &[&str]) -> Vec<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn only_what_the_owner_saw_may_end() {
        type Ids = &'static [&'static str];
        let cases: [(&str, [Ids; 3], Ids, bool, bool); 10] = [
            ("nothing runs", [&[], &[], &[]], &[], false, true),
            ("a turn", [&["t1"], &[], &[]], &[], true, false),
            (
                "a goal between two turns",
                [&[], &["g1"], &[]],
                &[],
                true,
                false,
            ),
            ("a terminal", [&[], &[], &["x1"]], &[], false, false),
            (
                "waiting for work, terminals agreed",
                [&[], &[], &["x1", "x2"]],
                &[],
                true,
                true,
            ),
            (
                "everything seen",
                [&["t1"], &["g1"], &["x1"]],
                &["t1", "g1", "x1"],
                false,
                true,
            ),
            (
                "a second turn since",
                [&["t1", "t2"], &[], &[]],
                &["t1"],
                false,
                false,
            ),
            (
                "a goal since",
                [&["t1"], &["g1"], &[]],
                &["t1"],
                false,
                false,
            ),
            (
                "another turn in place of the one seen",
                [&["t2"], &[], &[]],
                &["t1"],
                false,
                false,
            ),
            (
                "a terminal since",
                [&["t1"], &[], &["x1"]],
                &["t1"],
                false,
                false,
            ),
        ];
        for (name, [turns, goals, terminals], ids, all_terminals, allowed) in cases {
            let running = Running {
                turns: list(turns),
                goals: list(goals),
                terminals: list(terminals),
            };
            let agreed = Agreed {
                ids: list(ids),
                terminals: all_terminals,
            };
            let kind = may_stop(&running, &agreed).err().map(|error| error.kind);
            let want = (!allowed).then_some(Kind::ConfirmationRequired);
            assert_eq!(kind, want, "{name}");
        }
    }
}
