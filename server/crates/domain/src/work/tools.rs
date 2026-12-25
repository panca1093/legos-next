//! When a tool of Studio may run for the chat that asks, and what it is told when it may not.

use crate::{Error, Kind};

/// Some tools need the turn that asks to still be open.
pub fn ready(name: &str, busy: bool, agent_running: bool) -> bool {
    match name {
        "instructions_propose" => agent_running,
        "draft_propose" | "handoff" | "ask_user" => busy,
        "goal_propose" | "issue_report" => true,
        _ => false,
    }
}

/// A tool of agent-to-agent work runs only for the turn that is open.
pub fn a2a_ready(given: bool, busy: bool) -> bool {
    given && busy
}

pub fn unavailable() -> Error {
    Error::new(Kind::Forbidden, "Tool is unavailable in this session")
}

/// For a tool the chat was not given.
pub fn not_given(home: bool) -> Error {
    if home {
        return Error::new(
            Kind::Forbidden,
            "The home chat can only propose drafts; nothing starts until the user accepts a card",
        );
    }
    unavailable()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_waits_for_what_it_needs() {
        assert!(ready("goal_propose", false, false));
        assert!(ready("issue_report", false, false));
        assert!(ready("instructions_propose", false, true));
        assert!(!ready("instructions_propose", true, false));
        for name in ["draft_propose", "handoff", "ask_user"] {
            assert!(ready(name, true, false) && !ready(name, false, true));
        }
        assert!(!ready("other", true, true));
        assert!(not_given(true).detail.contains("only propose drafts"));
        assert_eq!(not_given(false).detail, unavailable().detail);
    }
}
