//! What an issue is told when its turn starts, and what woke it.

use serde_json::{Value, json};

use super::text;

pub(super) struct Told {
    pub prompt: String,
    pub wake_reason: String,
    /// Stored on the run as it is.
    pub wake: Value,
    /// The newest comment that the prompt knows of.
    pub last_comment_seq: i64,
}

/// Which files of the goal these are, by the folder that each is delivered in.
pub(super) fn files(listed: &Value) -> String {
    let named: Vec<String> = listed
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| format!("{} in {}/", text(file, "name"), file["index"]))
        .collect();
    named.join(", ")
}

/// An answer of the user, naming the files that came with it.
pub(super) fn with_files(answer: &str, added: Vec<Value>) -> String {
    match files(&Value::Array(added)) {
        names if names.is_empty() => answer.to_owned(),
        names => format!("{answer}\n(files: {names})").trim().to_owned(),
    }
}

/// Review checks are left out: a review issue satisfies them, and showing them made edit runs review too.
fn scope_section(goal: &Value, issue: &Value, all_issues: &[Value], checks: &[Value]) -> String {
    let mut out = String::from("\nScope: do only this issue and stop once its brief is met");
    out.push_str(if text(issue, "kind") == "review" {
        ".\n"
    } else {
        "; no extra reads or checks.\n"
    });
    let others: Vec<&Value> = all_issues
        .iter()
        .filter(|item| {
            item["id"] != issue["id"]
                && item["id"] != issue["parent_id"]
                && !matches!(text(item, "status"), "done" | "cancelled")
        })
        .collect();
    if !others.is_empty() {
        out.push_str("Other issues own this work; leave it to them:\n");
        for other in others {
            out.push_str(&format!("- {}\n", text(other, "title")));
        }
    }
    let criteria: Vec<&str> = goal["done_criteria"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();
    let checks: Vec<&Value> = checks
        .iter()
        .filter(|check| text(check, "kind") != "review")
        .collect();
    if !criteria.is_empty() || !checks.is_empty() {
        out.push_str("\nDone when:\n");
        for item in criteria {
            out.push_str(&format!("- {item}\n"));
        }
        for check in checks {
            out.push_str(&format!("- {}: {}\n", text(check, "kind"), check["spec"]));
        }
    }
    out
}

pub(super) fn told(
    goal: &Value,
    issue: &Value,
    all_issues: &[Value],
    checks: &[Value],
    packets: &[Value],
    comments: &[Value],
    job_conversations: &str,
) -> Told {
    let kind = text(issue, "kind");
    let wake_reason = match text(issue, "wake_reason") {
        "" => "assigned",
        other => other,
    };
    let mut parent_chain = vec![json!({"type": "goal", "id": goal["id"], "title": goal["title"]})];
    if let Some(parent_id) = issue["parent_id"].as_str()
        && let Some(parent) = all_issues.iter().find(|item| text(item, "id") == parent_id)
    {
        parent_chain.push(json!({"type": "issue", "id": parent["id"], "title": parent["title"]}));
    }
    parent_chain.push(json!({"type": "issue", "id": issue["id"], "title": issue["title"]}));
    let sub_issues: Vec<Value> = all_issues
        .iter()
        .filter(|item| item["parent_id"] == issue["id"])
        .map(|item| {
            json!({
                "id": item["id"],
                "title": item["title"],
                "agent_id": item["agent_id"],
                "status": item["status"],
                "summary": item["report"]["summary"],
            })
        })
        .collect();
    let last_comment_seq = issue["last_comment_seq"].as_i64().unwrap_or(0);
    let new_comments: Vec<&Value> = comments
        .iter()
        .filter(|c| c["seq"].as_i64().unwrap_or(0) > last_comment_seq)
        .collect();
    let max_comment_seq = new_comments
        .iter()
        .filter_map(|c| c["seq"].as_i64())
        .max()
        .unwrap_or(last_comment_seq);
    let bounded_packets: Vec<Value> = packets
        .iter()
        .rev()
        .take(10)
        .cloned()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let mut wake = json!({
        "reason": wake_reason,
        "parent_chain": parent_chain,
        "sub_issues": sub_issues,
        "packets": bounded_packets,
    });
    let attached = match files(&issue["files"]) {
        names if names.is_empty() => names,
        names => format!("Attached: {names}\n"),
    };
    let mut prompt = format!(
        "Issue: {}\n{}\n{attached}\nWake:\n- reason: {wake_reason}\n- goal: {} ({})\n",
        text(issue, "title"),
        text(issue, "brief"),
        text(goal, "title"),
        text(goal, "id"),
    );
    if parent_chain.len() > 2 {
        prompt.push_str(&format!(
            "- parent_issue: {} ({})\n",
            text(&parent_chain[1], "title"),
            text(&parent_chain[1], "id"),
        ));
    }
    if !sub_issues.is_empty() {
        prompt.push_str("Sub-issues:\n");
        for sub in &sub_issues {
            prompt.push_str(&format!(
                "- {} [{}]: {}\n",
                text(sub, "title"),
                text(sub, "status"),
                text(sub, "summary"),
            ));
        }
    }
    if !bounded_packets.is_empty() {
        prompt.push_str("Packets addressed to you:\n");
        for pkt in &bounded_packets {
            let from = if pkt["from"]["kind"] == "human" {
                "human".to_owned()
            } else {
                text(&pkt["from"], "agent_id").to_owned()
            };
            prompt.push_str(&format!(
                "- {} {} from {} [{}]: {}\n",
                text(pkt, "id"),
                text(pkt, "type"),
                from,
                text(pkt, "status"),
                text(pkt, "summary"),
            ));
        }
    }
    if !new_comments.is_empty() {
        prompt.push_str("New comments:\n");
        for comment in &new_comments {
            prompt.push_str(&format!("- {}:", text(comment, "author")));
            let body = text(comment, "body");
            if !body.is_empty() {
                prompt.push_str(&format!(" {body}"));
            }
            let names = files(&comment["files"]);
            if !names.is_empty() {
                prompt.push_str(&format!(" (files: {names})"));
            }
            prompt.push('\n');
        }
    }
    if issue["look"] == true {
        wake["look"] = json!(true);
        prompt.push_str(&format!(
            "Current blockers: {}\nChecks and evidence: {}\n",
            goal["blockers"],
            json!(checks)
        ));
        if !job_conversations.is_empty() {
            prompt.push_str("Job conversations:\n");
            prompt.push_str(job_conversations);
        }
        return Told {
            prompt,
            wake_reason: wake_reason.to_owned(),
            wake,
            last_comment_seq: max_comment_seq,
        };
    }
    prompt.push_str(&scope_section(goal, issue, all_issues, checks));
    if kind == "review" {
        prompt.push_str("\nReview the candidate in the current directory without changing it. Report verdict approve, or changes with notes.\n");
    }
    prompt.push_str("\nBefore you end your turn, call issue_report: status done with a short summary, or status blocked with the reason. The issue fails if you end without it.\n");
    Told {
        prompt,
        wake_reason: wake_reason.to_owned(),
        wake,
        last_comment_seq: max_comment_seq,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_section_names_siblings_and_drops_review_checks() {
        let ready = json!({"id":"a","title":"Mark PR ready","status":"todo"});
        let issues = vec![
            ready.clone(),
            json!({"id":"b","title":"Review the diff","status":"todo"}),
            json!({"id":"c","title":"Old work","status":"done"}),
        ];
        let checks = vec![
            json!({"kind":"command","spec":{"run":"gh pr view 71"}}),
            json!({"kind":"review","spec":{"agent":"Alfred"}}),
        ];
        let empty = json!({});
        let out = scope_section(&empty, &ready, &issues, &checks);
        assert!(out.contains("- Review the diff\n"));
        assert!(!out.contains("Old work") && !out.contains("- Mark PR ready"));
        assert!(out.contains("- command: ") && !out.contains("review: "));

        assert!(out.contains("no extra reads"));
        let review = json!({"id":"b","kind":"review","parent_id":"p","status":"todo"});
        let parent = json!({"id":"p","title":"Parent","status":"in_progress"});
        let out = scope_section(&empty, &review, &[review.clone(), parent], &checks);
        assert!(!out.contains("no extra reads") && !out.contains("Parent"));

        let lone = scope_section(&empty, &ready, std::slice::from_ref(&ready), &checks[1..]);
        assert!(!lone.contains("Other issues") && !lone.contains("Done when"));
    }

    #[test]
    fn criteria_are_included_in_worker_and_reviewer_prompts_above_checks() {
        let goal = json!({
            "id": "gol_1",
            "title": "Compare prices",
            "done_criteria": ["List all three shops", "Quote currency"],
        });
        let worker = json!({"id": "a", "kind": "read", "title": "Read", "brief": "Read shops", "status": "todo"});
        let reviewer = json!({"id": "r", "kind": "review", "title": "Review", "brief": "Review it", "status": "todo"});
        let checks = vec![
            json!({"kind": "command", "spec": {"run": "npm test"}}),
            json!({"kind": "review", "spec": {"agent": "Iris"}}),
        ];
        for issue in [&worker, &reviewer] {
            let prompt = told(
                &goal,
                issue,
                &[worker.clone(), reviewer.clone()],
                &checks,
                &[],
                &[],
                "",
            )
            .prompt;
            let expected = "\nDone when:\n- List all three shops\n- Quote currency\n- command: ";
            assert!(prompt.contains(expected), "{prompt}");
            let review_only = told(
                &goal,
                issue,
                std::slice::from_ref(&worker),
                &checks[1..],
                &[],
                &[],
                "",
            )
            .prompt;
            assert!(
                review_only.contains("\nDone when:\n- List all three shops\n- Quote currency\n"),
                "{review_only}"
            );
        }
    }
}
