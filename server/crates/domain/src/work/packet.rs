//! Who may send which packet of work to whom.

use crate::{Error, Kind, Result};

pub const TYPES: &[&str] = &[
    "DELEGATE",
    "REVIEW_REQUEST",
    "CHANGE_REQUEST",
    "ESCALATE_APPROVAL",
    "MEMORY_SYNC",
];

pub fn known(kind: &str) -> Result<()> {
    TYPES
        .contains(&kind)
        .then_some(())
        .ok_or_else(|| Error::new(Kind::Validation, "Unknown packet type"))
}

/// The token budget a sender names; `None` is a value that is not a whole number.
pub fn token_budget(value: Option<i64>) -> Result<i64> {
    value
        .filter(|n| (1..=10_000_000).contains(n))
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                "token_budget must be between 1 and 10000000",
            )
        })
}

/// An agent that was not told may delegate only in a goal it proposed.
pub fn can_delegate(told: Option<bool>, proposed_the_goal: bool) -> bool {
    told.unwrap_or(proposed_the_goal)
}

pub fn can_receive(told: Option<bool>) -> bool {
    told.unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_budgets_and_permissions() {
        assert!(TYPES.iter().all(|kind| known(kind).is_ok()));
        assert_eq!(known("HELLO").unwrap_err().detail, "Unknown packet type");
        for (value, ok) in [
            (Some(1), true),
            (Some(10_000_000), true),
            (Some(0), false),
            (Some(10_000_001), false),
            (None, false),
        ] {
            assert_eq!(token_budget(value).is_ok(), ok, "{value:?}");
        }
        assert!(can_delegate(None, true) && !can_delegate(None, false));
        assert!(!can_delegate(Some(false), true) && can_delegate(Some(true), false));
        assert!(can_receive(None) && !can_receive(Some(false)));
    }
}
