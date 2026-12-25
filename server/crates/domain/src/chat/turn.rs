//! How a turn may start and how it ends.

use crate::{Error, Kind, Result};

/// Reading is checked first: an engine that cannot enforce read-only is refused before a missing one.
pub fn can_start(read_only: bool, engine_reads_only: bool, installed: bool) -> Result<()> {
    if read_only && !engine_reads_only {
        return Err(Error::new(
            Kind::EngineUnsupported,
            "The engine cannot enforce read-only mode",
        ));
    }
    if !installed {
        return Err(Error::new(Kind::Engine, "Engine executable is missing"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnState {
    Completed,
    Cancelled,
    Failed,
}

impl TurnState {
    pub fn of(stop_reason: &str) -> Self {
        match stop_reason {
            "cancelled" => Self::Cancelled,
            "end_turn" => Self::Completed,
            _ => Self::Failed,
        }
    }

    /// As the message and the outcome of the turn name it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    /// The run calls a completed turn `ended`.
    pub fn run_name(self) -> &'static str {
        match self {
            Self::Completed => "ended",
            other => other.name(),
        }
    }
}

/// How a turn ended, for whoever waited for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub state: TurnState,
    pub error: Option<String>,
    pub usage: Option<EngineUsage>,
}

/// Counts as the engine sent them. A missing total stays missing, and cached tokens are kept:
/// a goal counts them as a tenth, which `Usage` of the run cannot tell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EngineUsage {
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub total: Option<i64>,
    pub cached: Option<i64>,
}

/// What the turn added to the engine's running total; a total that went down started again.
pub fn turn_cost(total: Option<i64>, before: Option<i64>) -> Option<i64> {
    total.map(|total| match before {
        Some(before) if total >= before => total - before,
        _ => total,
    })
}

/// The reply's closing words from its parts, each a type and a text: what it wrote after its last
/// tool call, else before it.
pub fn final_text(parts: &[(&str, &str)]) -> String {
    parts
        .rsplit(|(kind, _)| *kind == "tool")
        .map(|run| {
            run.iter()
                .filter(|(kind, _)| *kind == "text")
                .map(|(_, text)| *text)
                .collect::<String>()
        })
        .find(|text| !text.trim().is_empty())
        .unwrap_or_default()
}

/// Only a turn that failed keeps what the engine wrote to its error stream.
pub fn keeps_stderr(stop_reason: &str) -> bool {
    TurnState::of(stop_reason) == TurnState::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_is_refused_before_a_missing_engine() {
        assert_eq!(
            can_start(true, false, false).unwrap_err().kind,
            Kind::EngineUnsupported
        );
        assert_eq!(can_start(true, true, false).unwrap_err().kind, Kind::Engine);
        assert!(can_start(false, false, true).is_ok());
    }

    #[test]
    fn a_stop_reason_names_the_state_of_message_and_run() {
        let named = |reason| {
            let state = TurnState::of(reason);
            (state.name(), state.run_name())
        };
        assert_eq!(named("end_turn"), ("completed", "ended"));
        assert_eq!(named("cancelled"), ("cancelled", "cancelled"));
        assert_eq!(named("budget"), ("failed", "failed"));
    }

    #[test]
    fn a_turn_costs_what_it_added() {
        assert_eq!(turn_cost(Some(50), Some(20)), Some(30));
        assert_eq!(turn_cost(Some(5), Some(20)), Some(5));
        assert_eq!(turn_cost(Some(5), None), Some(5));
        assert_eq!(turn_cost(None, Some(5)), None);
    }

    #[test]
    fn final_text_is_what_follows_the_last_tool() {
        let (text, tool) = (|t| ("text", t), ("tool", ""));
        let parts = [
            text("Looking."),
            tool,
            text("Two bugs: A"),
            ("thought", "hm"),
            text(" and B"),
        ];
        assert_eq!(final_text(&parts), "Two bugs: A and B");
        assert_eq!(final_text(&[text("Fixed it."), tool]), "Fixed it.");
        assert_eq!(final_text(&[tool]), "");
    }
}

#[cfg(test)]
mod stderr_tests {
    use super::*;

    #[test]
    fn only_a_failed_turn_keeps_stderr() {
        assert!(keeps_stderr("refusal"));
        assert!(!keeps_stderr("end_turn") && !keeps_stderr("cancelled"));
    }
}
