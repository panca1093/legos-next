use super::*;

#[test]
fn goal_transitions_follow_the_table() {
    let states = ["proposed", "running", "review", "done", "discarded"];
    let legal = [
        ("proposed", "running"),
        ("proposed", "discarded"),
        ("running", "review"),
        ("running", "discarded"),
        ("review", "running"),
        ("review", "done"),
        ("review", "discarded"),
    ];
    for from in states {
        for to in states {
            assert_eq!(
                goal_step(from, to).is_ok(),
                legal.contains(&(from, to)),
                "{from}→{to}"
            );
        }
    }
}

#[test]
fn issue_transitions_follow_the_table() {
    assert!(issue_step("todo", "in_progress").is_ok());
    assert!(issue_step("blocked", "todo").is_ok());
    assert!(issue_step("done", "todo").is_err());
    assert!(issue_step("cancelled", "in_progress").is_err());
    assert!(issue_step("todo", "blocked").is_ok());
    assert_eq!(
        issue_step("todo", "done").unwrap_err().detail,
        "A todo issue cannot become done"
    );
}

#[test]
fn a_delivery_fences_a_goal_until_it_ends() {
    for (before, after, ok) in [
        ("pending", "pending", false),
        ("pending", "", false),
        ("pending", "failed", true),
        ("pending", "pr_open", true),
        ("pending", "branch_ready", true),
        ("failed", "pending", true),
    ] {
        assert_eq!(
            delivery_change(before, after).is_ok(),
            ok,
            "{before}→{after}"
        );
    }
    for (status, delivery, ok) in [
        ("running", "", true),
        ("review", "failed", true),
        ("review", "pending", false),
        ("done", "", false),
        ("proposed", "", false),
    ] {
        assert_eq!(
            editable(status, delivery).is_ok(),
            ok,
            "{status} {delivery}"
        );
    }
}

#[test]
fn only_later_plan_steps_are_locked_and_only_go_starts() {
    assert!(plan_locked("drf_1", 1));
    assert!(!plan_locked("drf_1", 0) && !plan_locked("", 1));
    for (text, go) in [
        ("go", true),
        (" Start! ", true),
        ("GO.", true),
        ("go now", false),
        ("", false),
    ] {
        assert_eq!(says_go(text), go, "{text:?}");
    }
}

#[test]
fn a_goal_is_accepted_only_when_all_is_done_and_passed() {
    let ready = Review {
        status: "review",
        issues: &["done", "cancelled"],
        delivery: None,
        candidate: Some("new"),
        checks: &[("passed", "new")],
    };
    let detail = |review: &Review, publishing| claim(review, publishing).map_err(|e| e.detail);
    assert_eq!(detail(&ready, false), Ok(()));
    let without_code = Review {
        candidate: None,
        checks: &[("passed", "old")],
        ..ready
    };
    assert_eq!(detail(&without_code, false), Ok(()));

    let failed = Review {
        delivery: Some("failed"),
        ..ready
    };
    assert_eq!(detail(&failed, true), Ok(()));
    let checks = "Every check must pass at the current candidate";
    let cases: [(Review, bool, &str); 11] = [
        (
            Review {
                status: "running",
                ..ready
            },
            false,
            "Only a goal in review can be accepted",
        ),
        (
            Review {
                issues: &["todo"],
                ..ready
            },
            false,
            "Goal has outstanding issues and cannot be accepted",
        ),
        (
            Review {
                issues: &["in_progress"],
                ..ready
            },
            false,
            "Goal has outstanding issues and cannot be accepted",
        ),
        (
            Review {
                issues: &["in_review"],
                ..ready
            },
            false,
            "Goal has outstanding issues and cannot be accepted",
        ),
        (
            Review {
                issues: &["blocked"],
                ..ready
            },
            false,
            "Goal has outstanding issues and cannot be accepted",
        ),
        (
            Review {
                checks: &[("failed", "new")],
                ..ready
            },
            false,
            checks,
        ),
        (
            Review {
                checks: &[("passed", "old")],
                ..ready
            },
            false,
            checks,
        ),
        (failed, false, "Delivery failed; retry through publish"),
        (
            Review {
                delivery: Some("pending"),
                ..ready
            },
            true,
            "Delivery is running",
        ),
        (
            Review {
                delivery: Some("pr_open"),
                ..ready
            },
            false,
            "The goal was already delivered",
        ),
        (ready, true, "There is no failed delivery to retry"),
    ];
    for (review, publishing, want) in cases {
        assert_eq!(detail(&review, publishing), Err(want.into()), "{want}");
    }
}

#[test]
fn limits_block_when_used_up() {
    assert!(limit_reached(100, 100, 1.0, 30.0).is_some());
    assert!(limit_reached(99, 100, 1.0, 30.0).is_none());
    assert!(limit_reached(10, 100, 30.0, 30.0).is_some());
    for (key, value, ok) in [
        ("minutes", 0, false),
        ("minutes", 1, true),
        ("minutes", 1440, true),
        ("minutes", 1441, false),
        ("tokens", 1441, true),
        ("tokens", 10_000_000, true),
        ("tokens", 10_000_001, false),
        ("tokens", 0, false),
    ] {
        assert_eq!(limit_in_range(key, value), ok, "{key} {value}");
    }
}

#[test]
fn cache_reads_count_at_ten_percent() {
    assert_eq!(tokens(Some(1000), 0, 0, 500), 550);
    assert_eq!(tokens(None, 10, 5, 0), 15);
    assert_eq!(tokens(Some(0), 10, 5, 20), 17);
}

#[test]
fn a_packet_budget_stops_before_a_run_and_after_one() {
    assert!(budget_spent(100, 100) && !budget_spent(99, 100));
    assert!(budget_exceeded(101, 100) && !budget_exceeded(100, 100));
}

#[test]
fn transient_failure_classification() {
    for err in [
        "engine closed stdout: exit status 1",
        "Request timed out after 300s",
        "API rate limit exceeded",
        "HTTP 429 Too Many Requests",
        "status 429 from upstream",
        "Upstream overloaded, try again",
        "connection reset by peer",
        "service temporarily unavailable",
        "503 Service Unavailable",
        "502 Bad Gateway",
        "504 Gateway Timeout",
        "author lookup timed out",
        "missing field in response: timeout",
    ] {
        assert!(is_transient_failure(err), "expected transient: {err}");
    }

    for err in [
        "",
        "Turn stopped: budget_exhausted",
        "401 Unauthorized",
        "403 Forbidden",
        "unauthenticated: sign in required",
        "auth failed: token expired",
        "auth expired",
        "authentication required",
        "executable is missing from PATH",
        "permission denied writing file",
        "engine_unsupported: ask mode",
        "rate limit: auth failed",
        "HTTP 429 budget exceeded",
        "permission denied: request timed out",
        "issue 5030 failed",
        "id_429 error",
        "port 5020 refused",
        "exit code 5041",
        "no issue_report",
        "compilation failed",
    ] {
        assert!(!is_transient_failure(err), "expected non-transient: {err}");
    }
}

#[test]
fn only_an_issue_that_changes_nothing_is_retried_and_only_twice() {
    let error = "engine closed stdout";
    assert!(retries("read", 0, error) && retries("review", 1, error));
    assert!(!retries("edit", 0, error));
    assert!(!retries("read", MAX_TRANSIENT_RETRIES, error));
    assert!(!retries("read", 0, "budget_exhausted"));
    assert_eq!((MAX_TRANSIENT_RETRIES, MAX_FIX_ROUNDS), (2, 2));
}

#[test]
fn the_end_of_a_turn_decides_the_issue() {
    let quiet = Turn {
        over_budget: None,
        state: "completed",
        error: "boom",
        report: "",
        reason: "No key",
        escalation: None,
    };
    let cases = [
        (
            Turn {
                over_budget: Some((101, 100)),
                report: "done",
                ..quiet
            },
            End::Blocked(
                Cause::JobTokens,
                "Packet token budget exceeded (101 of 100 tokens)".into(),
            ),
        ),
        (
            Turn {
                state: "failed",
                report: "done",
                ..quiet
            },
            End::Blocked(Cause::Failed, "boom".into()),
        ),
        (
            Turn {
                report: "done",
                escalation: Some("?"),
                ..quiet
            },
            End::Done,
        ),
        (
            Turn {
                report: "blocked",
                escalation: Some("?"),
                ..quiet
            },
            End::Blocked(Cause::Question, "No key".into()),
        ),
        (
            Turn {
                escalation: Some("May I?"),
                ..quiet
            },
            End::Blocked(Cause::Question, "May I?".into()),
        ),
        (quiet, End::Silent),
    ];
    for (turn, want) in cases {
        assert_eq!(end_of_issue(&turn), want);
    }
    assert!(approves("approve") && approves("") && !approves("changes"));
}
