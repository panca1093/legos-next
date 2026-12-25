use super::*;

fn record(chat: TurnChat) -> Run {
    let info = chat.info();
    new_run(&chat, &info, "kai", "e".into(), "now".into())
}

#[test]
fn a_run_says_what_woke_it_and_where_it_belongs() {
    let issue = IssueChat {
        issue_id: "iss".into(),
        goal_id: "gol".into(),
        session_id: Some("ses".into()),
        kind: "edit".into(),
        ..IssueChat::default()
    };
    let run = record(TurnChat::Issue(issue.clone()));
    assert_eq!(run.wake_reason, "assigned");
    assert_eq!(run.issue_id.as_deref(), Some("iss"));
    assert_eq!(run.session_id.as_deref(), Some("ses"));
    assert!(!TurnChat::Issue(issue).info().read_only);

    let session = StoredChat {
        info: ChatInfo {
            kind: ChatKind::Session,
            id: "ses".into(),
            agent_id: String::new(),
            space_id: "s".into(),
            source_id: None,
            goal_id: String::new(),
            access: None,
            read_only: false,
        },
        lead_agent_id: String::new(),
        worktree_id: None,
        handoff_id: None,
        model: Value::Null,
        effort: Value::Null,
        run_id: None,
    };
    let run = record(TurnChat::Stored(session));
    assert_eq!(run.wake_reason, "chat");
    assert_eq!((run.issue_id, run.goal_id), (None, None));
    assert_eq!(run.session_id.as_deref(), Some("ses"));
}
