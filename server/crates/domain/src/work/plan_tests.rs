use super::*;

fn member(id: &'static str, engine_id: &'static str, in_space: bool) -> Member<'static> {
    let name = match id {
        "a1" => "Kai",
        "a2" => "Pia",
        _ => "Out",
    };
    Member {
        id,
        name,
        engine_id,
        in_space,
    }
}

fn issue(key: &'static str, kind: &'static str, needs: &[&str]) -> Issue<'static> {
    Issue {
        key,
        kind,
        agent: "kai",
        source: "",
        blocked_by: needs.iter().map(|key| (*key).to_owned()).collect(),
    }
}

fn check_of(kind: &'static str) -> Check<'static> {
    Check {
        kind,
        run: "true",
        url: "http://x",
        agent: "",
    }
}

fn proposal(issues: Vec<Issue<'static>>) -> Proposal<'static> {
    Proposal {
        title: "Plan",
        minutes: 30,
        tokens: 80_000,
        kind: "",
        done_criteria: vec!["Meets the brief"],
        criteria_mode: CriteriaMode::Required,
        checks: vec![],
        issues,
    }
}

const REPOS: &[(&str, &str)] = &[("src_1", "one")];

fn run(proposal: &Proposal, repos: &[(&'static str, &str)]) -> Result<Plan<'static>> {
    let roster = [
        member("a1", "eng_fake", true),
        member("a2", "eng_pi", true),
        member("a3", "eng_fake", false),
    ];
    check(proposal, &roster, repos)
}

fn refused(proposal: &Proposal, repos: &[(&'static str, &str)]) -> (Kind, String) {
    let error = run(proposal, repos).unwrap_err();
    (error.kind, error.detail)
}

#[test]
fn a_plan_without_a_title_issues_or_sane_limits_is_refused() {
    let shape = "a plan needs a title and at least one issue";
    let limits = "limits out of range: minutes 1-1440, tokens 1-10000000";
    let long: &'static str = Box::leak("x".repeat(201).into_boxed_str());
    let one = || vec![issue("a", "read", &[])];
    for (bad, want) in [
        (
            Proposal {
                title: "",
                ..proposal(one())
            },
            shape,
        ),
        (
            Proposal {
                title: long,
                ..proposal(one())
            },
            shape,
        ),
        (proposal(vec![]), shape),
        (
            Proposal {
                minutes: 0,
                ..proposal(one())
            },
            limits,
        ),
        (
            Proposal {
                tokens: 10_000_001,
                ..proposal(one())
            },
            limits,
        ),
    ] {
        assert_eq!(refused(&bad, REPOS), (Kind::PlanInvalid, want.into()));
    }
}

#[test]
fn checks_say_what_to_run_and_who_reviews() {
    let pi = "agent \"Pia\" runs on an engine without MCP over HTTP and cannot review";
    let cases = [
        (
            Check {
                run: " ",
                ..check_of("command")
            },
            "a command check needs spec.run, the shell command to run",
        ),
        (
            Check {
                url: "",
                ..check_of("http")
            },
            "an http check needs spec.url",
        ),
        (check_of("look"), "unknown check kind \"look\""),
        (
            Check {
                agent: "Pia",
                ..check_of("review")
            },
            pi,
        ),
        (
            check_of("command"),
            "command and http checks need an edit issue; a goal without a candidate has none",
        ),
    ];
    for (check, want) in cases {
        let bad = Proposal {
            checks: vec![check],
            ..proposal(vec![issue("a", "read", &[])])
        };
        assert_eq!(refused(&bad, REPOS), (Kind::PlanInvalid, want.into()));
    }
}

#[test]
fn each_issue_has_a_key_an_agent_of_the_space_and_one_repository_to_edit() {
    let named = |agent, source| Issue {
        agent,
        source,
        ..issue("a", "edit", &[])
    };
    let cases = [
        (
            vec![issue("", "read", &[])],
            "issue keys must be unique and non-empty (\"\")",
        ),
        (
            vec![issue("a", "read", &[]), issue("a", "read", &[])],
            "issue keys must be unique and non-empty (\"a\")",
        ),
        (
            vec![issue("a", "play", &[])],
            "issue a: unknown kind \"play\"",
        ),
        (vec![named("Nobody", "")], "unknown agent \"Nobody\""),
        (
            vec![named("Out", "")],
            "agent \"Out\" is not allowed in this space",
        ),
    ];
    for (issues, want) in cases {
        assert_eq!(
            refused(&proposal(issues), REPOS),
            (Kind::PlanInvalid, want.into())
        );
    }
    let two = [("src_1", "one"), ("src_2", "two")];
    assert_eq!(
        refused(&proposal(vec![named("Kai", "three")]), &two),
        (
            Kind::OutsideSpace,
            "issue a: \"three\" is not a repo source in this space".into()
        )
    );
    assert_eq!(
        refused(&proposal(vec![named("Kai", "")]), &two).1,
        "issue a: an edit issue needs a repo source"
    );
    let both = vec![
        named("Kai", "one"),
        Issue {
            source: "src_2",
            ..issue("b", "edit", &[])
        },
    ];
    assert_eq!(
        refused(&proposal(both), &two).1,
        "edit issues may change only one repo"
    );
}

#[test]
fn a_good_plan_gets_its_agents_repository_and_type() {
    let edit = run(&proposal(vec![issue("a", "", &[])]), REPOS).unwrap();
    assert_eq!(edit.kind, "code");
    assert_eq!(
        edit.issues,
        [Assigned {
            agent_id: "a1",
            kind: "edit",
            source_id: Some("src_1")
        }]
    );
    let read = run(&proposal(vec![issue("a", "read", &[])]), REPOS).unwrap();
    assert_eq!(
        (read.kind.as_str(), read.issues[0].source_id),
        ("research", None)
    );
    let named = Proposal {
        kind: "ops",
        ..proposal(vec![issue("a", "read", &[])])
    };
    assert_eq!(run(&named, REPOS).unwrap().kind, "ops");
}

#[test]
fn unknown_dependency_is_rejected() {
    let plan = proposal(vec![issue("a", "edit", &["ghost"])]);
    assert_eq!(
        refused(&plan, REPOS).1,
        "issue a needs unknown issue \"ghost\""
    );
}

#[test]
fn cycles_are_rejected() {
    let plan = proposal(vec![issue("a", "edit", &["b"]), issue("b", "edit", &["a"])]);
    assert!(refused(&plan, REPOS).1.starts_with("needs form a cycle"));
    assert!(run(&proposal(vec![issue("a", "edit", &["a"])]), REPOS).is_err());
}

#[test]
fn review_must_need_every_edit_issue() {
    let edits = || [issue("a", "edit", &[]), issue("b", "edit", &[])];
    let with = |needs: &[&str]| {
        let mut issues = Vec::from(edits());
        issues.push(issue("r", "review", needs));
        proposal(issues)
    };
    assert_eq!(
        refused(&with(&["a"]), REPOS).1,
        "review issue r must need editing issue b"
    );
    assert!(run(&with(&["a", "b"]), REPOS).is_ok());
    let through_another = proposal(vec![
        issue("a", "edit", &[]),
        issue("b", "read", &["a"]),
        issue("r", "review", &["b"]),
    ]);
    assert!(run(&through_another, REPOS).is_ok());
}

#[test]
fn done_criteria_are_required_and_bounded_when_mode_is_required() {
    let want = "done_criteria needs 1-12 non-empty items describing when the task is done";
    let long: &'static str = Box::leak("x".repeat(501).into_boxed_str());
    let one = || vec![issue("a", "read", &[])];
    for (name, items) in [
        ("empty", vec![]),
        ("spaces", vec![" ", "\t\n"]),
        ("overlong", vec![long]),
        ("thirteen", vec!["ok"; 13]),
    ] {
        let bad = Proposal {
            done_criteria: items,
            ..proposal(one())
        };
        assert_eq!(
            refused(&bad, REPOS),
            (Kind::PlanInvalid, want.into()),
            "{name}"
        );
    }
    let trimmed = run(
        &Proposal {
            done_criteria: vec![" First ", "", long],
            ..proposal(one())
        },
        REPOS,
    )
    .unwrap();
    assert_eq!(trimmed.done_criteria, vec!["First"]);
    let twelve = run(
        &Proposal {
            done_criteria: vec!["ok"; 12],
            ..proposal(one())
        },
        REPOS,
    )
    .unwrap();
    assert_eq!(twelve.done_criteria.len(), 12);

    // Optional mode allows empty criteria (owner-written tasks) but still rejects invalid non-empty lists.
    let optional_empty = run(
        &Proposal {
            done_criteria: vec![],
            criteria_mode: CriteriaMode::Optional,
            ..proposal(one())
        },
        REPOS,
    )
    .unwrap();
    assert!(optional_empty.done_criteria.is_empty());
    let optional_spaces = Proposal {
        done_criteria: vec![" "],
        criteria_mode: CriteriaMode::Optional,
        ..proposal(one())
    };
    assert_eq!(
        refused(&optional_spaces, REPOS),
        (Kind::PlanInvalid, want.into())
    );
}
