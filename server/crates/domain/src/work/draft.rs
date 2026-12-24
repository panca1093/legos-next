//! What a draft card may hold.

use crate::{Error, Kind, Result};

pub fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::DraftInvalid, detail)
}

pub fn text(value: Option<&str>, key: &str, max: usize) -> Result<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.chars().count() <= max)
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("{key} must contain 1-{max} characters")))
}

/// Blank and overlong items are dropped before they are counted.
pub fn criteria<'a>(items: impl Iterator<Item = &'a str>) -> Result<Vec<String>> {
    let criteria: Vec<String> = items
        .map(str::trim)
        .filter(|item| !item.is_empty() && item.chars().count() <= 500)
        .map(str::to_owned)
        .collect();
    if criteria.is_empty() || criteria.len() > 12 {
        return Err(invalid("done_criteria needs 1-12 items"));
    }
    Ok(criteria)
}

pub fn goal_type(kind: &str) -> Result<()> {
    super::plan::TYPES
        .contains(&kind)
        .then_some(())
        .ok_or_else(|| invalid("type is not a goal type"))
}

pub fn plan_size(goals: usize) -> Result<()> {
    (2..=4)
        .contains(&goals)
        .then_some(())
        .ok_or_else(|| invalid("a plan needs 2-4 goals"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_bounded() {
        assert_eq!(text(Some(" a "), "title", 1).unwrap(), "a");
        for value in [None, Some(" "), Some("ab")] {
            assert_eq!(
                text(value, "title", 1).unwrap_err().detail,
                "title must contain 1-1 characters"
            );
        }
        let long = "x".repeat(501);
        assert_eq!(
            criteria([" a ", "", &long].into_iter()).unwrap(),
            ["a".to_owned()]
        );
        assert!(criteria(std::iter::repeat_n("a", 12)).is_ok());
        assert!(criteria(std::iter::repeat_n("a", 13)).is_err());
        assert!(criteria([""].into_iter()).is_err());
        assert!(goal_type("code").is_ok() && goal_type("play").is_err());
        for (n, ok) in [(1, false), (2, true), (4, true), (5, false)] {
            assert_eq!(plan_size(n).is_ok(), ok, "{n}");
        }
        assert_eq!(invalid("x").kind, Kind::DraftInvalid);
    }
}
