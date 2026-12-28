//! Why a goal stands still, and what the user can do about it. The cause is stored when the work stops,
//! never read from the words of the reason.

use super::goal::limit_in_range;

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

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cause| cause.name() == name)
    }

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

/// What an action depends on, each as used and allowed.
#[derive(Default)]
pub struct Facts {
    pub tokens: (i64, i64),
    pub minutes: (f64, f64),
    pub job_tokens: i64,
    /// Somebody in the space can review by now.
    pub reviewer: bool,
}

const MORE_TOKENS: i64 = 80_000;
const MORE_MINUTES: f64 = 30.0;

/// A new total for tokens, when one is allowed.
fn more_tokens(used: i64) -> Option<i64> {
    let total = (used + MORE_TOKENS + 9_999) / 10_000 * 10_000;
    limit_in_range("tokens", total).then_some(total)
}

/// The actions that move the work on. None when nothing the user presses here can.
pub fn actions(cause: Cause, facts: &Facts) -> Vec<Action> {
    let one = match cause {
        Cause::Question => Some(Action::Answer),
        Cause::Failed => Some(Action::Retry),
        Cause::JobTokens => more_tokens(facts.job_tokens).map(Action::RaiseJobTokens),
        Cause::Limits => raised(facts),
        Cause::NoReviewer => facts.reviewer.then_some(Action::Continue),
        Cause::Checks | Cause::NoFixer | Cause::Interrupted | Cause::Unexpected => {
            Some(Action::Continue)
        }
        Cause::Cancelled | Cause::Waits => None,
    };
    one.into_iter().collect()
}

/// Raises every limit that is used up, or none: one that stays would stop the goal again.
fn raised(facts: &Facts) -> Option<Action> {
    let tokens = (facts.tokens.0 >= facts.tokens.1).then(|| more_tokens(facts.tokens.0));
    let minutes = (facts.minutes.0 >= facts.minutes.1).then(|| {
        let total = ((facts.minutes.0 + MORE_MINUTES).ceil() as i64).min(24 * 60);
        (total as f64 > facts.minutes.0).then_some(total)
    });
    if tokens == Some(None) || minutes == Some(None) {
        return None;
    }
    Some(Action::RaiseLimits {
        tokens: tokens.flatten(),
        minutes: minutes.flatten(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_is_listed_only_when_it_can_help() {
        let free = || Facts {
            tokens: (10, 80_000),
            minutes: (1.0, 30.0),
            ..Facts::default()
        };
        let limits = |tokens, minutes| vec![Action::RaiseLimits { tokens, minutes }];
        let cases = [
            (Cause::Question, free(), vec![Action::Answer]),
            (Cause::Failed, free(), vec![Action::Retry]),
            (
                Cause::JobTokens,
                Facts {
                    job_tokens: 101,
                    ..free()
                },
                vec![Action::RaiseJobTokens(90_000)],
            ),
            (
                Cause::JobTokens,
                Facts {
                    job_tokens: 9_990_000,
                    ..free()
                },
                vec![],
            ),
            (
                Cause::Limits,
                Facts {
                    minutes: (30.4, 30.0),
                    ..free()
                },
                limits(None, Some(61)),
            ),
            (
                Cause::Limits,
                Facts {
                    tokens: (81_000, 80_000),
                    ..free()
                },
                limits(Some(170_000), None),
            ),
            (
                Cause::Limits,
                Facts {
                    tokens: (80_000, 80_000),
                    minutes: (30.0, 30.0),
                    ..free()
                },
                limits(Some(160_000), Some(60)),
            ),
            (
                Cause::Limits,
                Facts {
                    minutes: (1430.0, 1430.0),
                    ..free()
                },
                limits(None, Some(1440)),
            ),
            (
                Cause::Limits,
                Facts {
                    minutes: (1440.0, 1440.0),
                    ..free()
                },
                vec![],
            ),
            (
                Cause::Limits,
                Facts {
                    tokens: (80_000, 80_000),
                    minutes: (1440.0, 1440.0),
                    ..free()
                },
                vec![],
            ),
            (Cause::NoReviewer, free(), vec![]),
            (
                Cause::NoReviewer,
                Facts {
                    reviewer: true,
                    ..free()
                },
                vec![Action::Continue],
            ),
            (Cause::Cancelled, free(), vec![]),
            (Cause::Waits, free(), vec![]),
        ];
        for (cause, facts, want) in cases {
            assert_eq!(actions(cause, &facts), want, "{cause:?}");
        }
        for cause in Cause::ALL {
            assert_eq!(Cause::named(cause.name()), Some(cause));
        }
    }
}
