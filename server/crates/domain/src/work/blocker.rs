//! Why a goal stands still, and what the user can do about it. The cause is stored when the work stops,
//! never read from the words of the reason.

/// What stopped a job or its goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    /// An agent asked something that only the user can answer.
    Question,
    /// The turn of a job broke, ended without a report or was cut off.
    Failed,
    /// The tokens that a lead gave a job are used up.
    JobTokens,
    /// The time or the tokens of the goal are used up.
    Limits,
    /// A check still fails after the automatic repairs.
    Checks,
    /// A check fails and nobody edited, so nobody can repair it.
    NoFixer,
    /// Nobody in the space can review.
    NoReviewer,
    /// A job was cancelled, and the goal needs it.
    Cancelled,
    /// A job waits for one that cannot finish.
    Waits,
    /// The server stopped between two steps.
    Interrupted,
    /// An error that none of the above names.
    Unexpected,
}

impl Cause {
    pub const ALL: [Self; 11] = [
        Self::Question,
        Self::Failed,
        Self::JobTokens,
        Self::Limits,
        Self::Checks,
        Self::NoFixer,
        Self::NoReviewer,
        Self::Cancelled,
        Self::Waits,
        Self::Interrupted,
        Self::Unexpected,
    ];

    /// The name in the API and in the store.
    pub fn name(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::Failed => "failed",
            Self::JobTokens => "job_tokens",
            Self::Limits => "limits",
            Self::Checks => "checks",
            Self::NoFixer => "no_fixer",
            Self::NoReviewer => "no_reviewer",
            Self::Cancelled => "cancelled",
            Self::Waits => "waits",
            Self::Interrupted => "interrupted",
            Self::Unexpected => "unexpected",
        }
    }
}

/// What the user can do. The routes accept exactly the actions that are listed.
#[derive(Debug, PartialEq)]
pub enum Action {
    Answer,
    Retry,
    /// The new total for the job.
    RaiseJobTokens(i64),
    /// The new totals of the goal, for what is used up.
    RaiseLimits {
        tokens: Option<i64>,
        minutes: Option<i64>,
    },
    Continue,
}

/// The numbers that an action depends on.
pub struct Spent {
    pub tokens: (i64, i64),
    pub minutes: (f64, f64),
    pub job_tokens: (i64, i64),
}

/// The actions that move the work on. None when nothing the user presses here can.
pub fn actions(_cause: Cause, _spent: &Spent) -> Vec<Action> {
    todo!("step 1 of plan-task-blockers.md")
}
