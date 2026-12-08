package handlers

import (
	"errors"
	"strings"
	"testing"
	"time"

	"factory/internal/mcp"
)

func (f *issueFixture) lead(goalID, agent string) {
	f.t.Helper()
	if _, err := f.d.db.Exec("UPDATE goals SET data=json_set(data,'$.proposed_by',?) WHERE id=?", f.agents[agent], goalID); err != nil {
		f.t.Fatal(err)
	}
}

func (f *issueFixture) running(goalID, key, agent, parent string) string {
	f.t.Helper()
	id := f.issue(goalID, key, agent, "read")
	if _, err := f.d.db.Exec("UPDATE issues SET state='running',data=json_set(data,'$.state','running','$.parent_id',?) WHERE id=?", parent, id); err != nil {
		f.t.Fatal(err)
	}
	if parent == "" {
		if _, err := f.d.db.Exec("UPDATE issues SET data=json_remove(data,'$.parent_id') WHERE id=?", id); err != nil {
			f.t.Fatal(err)
		}
	}
	return id
}

func (f *issueFixture) delegate(agent, issueID, assignee string) error {
	f.t.Helper()
	_, err := f.d.exec.(*executor).createSubIssue(f.t.Context(), mcp.Session{SpaceID: f.space, AgentID: f.agents[agent], IssueID: issueID},
		[]byte(encode(object{"title": "sub", "assignee": assignee})))
	return err
}

func wantCode(t *testing.T, err error, code string) {
	t.Helper()
	var p problem
	if !errors.As(err, &p) || p.code != code {
		t.Fatalf("err = %v, want code %s", err, code)
	}
}

func TestBuilderDelegatesToTesterAndResumes(t *testing.T) {
	f := newIssueFixture(t, map[string]any{
		"Kai": [][]object{
			{{"mcp": "issue_create", "args": object{"title": "Test the handler", "brief": "run go test", "assignee": "Tess"}}},
			report(object{"status": "done", "summary": "built and tested"}),
		},
		"Tess": [][]object{report(object{"status": "done", "summary": "tests pass"})},
	}, "Kai", "Tess")
	goalID := f.goal("active")
	f.lead(goalID, "Kai")
	builder := f.issue(goalID, "build", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", builder) == "done" })

	issues, _ := f.d.db.List("issues", goalID)
	if len(issues) != 2 {
		t.Fatalf("issues = %v", issues)
	}
	child := issues[1]
	if child["parent_id"] != builder || child["agent_id"] != f.agents["Tess"] || child["state"] != "done" {
		t.Fatalf("sub-issue = %v", child)
	}
	if needs, _ := parseList(f.data("issues", builder)["blocked_by"]); len(needs) != 1 || needs[0] != child["key"] {
		t.Fatalf("builder blocked_by = %v", needs)
	}
	runs := f.call("GET", "/issues/"+builder+"/runs", nil, 200)["items"].([]any)
	if len(runs) != 2 {
		t.Fatalf("builder runs = %v", runs)
	}
	first, resumed := sub(runs[0].(map[string]any), "wake"), sub(runs[1].(map[string]any), "wake")
	subs := resumed["sub_issues"].([]any)
	if first["reason"] != "assigned" || resumed["reason"] != "unblocked" || len(subs) != 1 {
		t.Fatalf("first = %v, resumed = %v", first, resumed)
	}
	if got := subs[0].(map[string]any); got["status"] != "done" || got["summary"] != "tests pass" {
		t.Fatalf("sub-issue in wake = %v", got)
	}
	if chain := resumed["parent_chain"].([]any); len(chain) != 2 {
		t.Fatalf("builder chain = %v", chain)
	}
	childRuns := f.call("GET", "/issues/"+stringValue(child["id"])+"/runs", nil, 200)["items"].([]any)
	if chain := sub(childRuns[0].(map[string]any), "wake")["parent_chain"].([]any); len(chain) != 3 {
		t.Fatalf("sub-issue chain = %v", chain)
	}
	if got := f.data("issues", builder)["report"]; got == nil {
		t.Fatal("builder has no final report")
	}
}

func TestDelegationRules(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai", "Tess")
	other := stringValue(f.call("POST", "/spaces", object{"name": "other"}, 201)["id"])
	f.call("POST", "/agents", object{"name": "Out", "role": "Tester", "engine_id": "eng_fake", "space_ids": []string{other}}, 201)
	picky := f.call("POST", "/agents", object{"name": "Picky", "role": "Tester", "engine_id": "eng_fake", "can_receive": false}, 201)
	if picky["can_receive"] != false {
		t.Fatalf("agent = %v", picky)
	}
	goalID := f.goal("active")
	f.lead(goalID, "Kai")
	top := f.running(goalID, "top", "Kai", "")

	wantCode(t, f.delegate("Kai", top, "Kai"), "self_assign")
	wantCode(t, f.delegate("Kai", top, "Out"), "outside_space")
	wantCode(t, f.delegate("Kai", top, "Picky"), "forbidden")
	wantCode(t, f.delegate("Kai", top, "Nobody"), "outside_space")

	notLead := f.running(goalID, "tess", "Tess", "")
	wantCode(t, f.delegate("Tess", notLead, "Kai"), "forbidden")
	if _, err := f.d.db.Exec("UPDATE agents SET data=json_set(data,'$.can_delegate',json('false')) WHERE id=?", f.agents["Kai"]); err != nil {
		t.Fatal(err)
	}
	wantCode(t, f.delegate("Kai", top, "Tess"), "forbidden")

	if _, err := f.d.db.Exec("UPDATE agents SET data=json_set(data,'$.can_delegate',json('true')) WHERE id=?", f.agents["Kai"]); err != nil {
		t.Fatal(err)
	}
	child := f.running(goalID, "child", "Tess", top)
	wantCode(t, f.delegate("Tess", child, "Kai"), "depth_exceeded")

	issues, _ := f.d.db.List("issues", goalID)
	if len(issues) != 3 {
		t.Fatalf("a refused delegation created an issue: %d issues", len(issues))
	}
}

func TestMentionDoesNotWakeAnotherAgent(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}, "Tess": [][]object{report(object{"status": "done"})}}, "Kai", "Tess")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "build", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" })
	f.call("POST", "/issues/"+issueID+"/comments", object{"body": "@Tess please look at this"}, 201)
	time.Sleep(3 * commentDebounce)
	issues, _ := f.d.db.List("issues", goalID)
	var runs int
	if err := f.d.db.QueryRow("SELECT count(*) FROM runs WHERE json_extract(data,'$.agent_id')=?", f.agents["Tess"]).Scan(&runs); err != nil || runs != 0 || len(issues) != 1 {
		t.Fatalf("mention started work: runs=%d issues=%d err=%v", runs, len(issues), err)
	}
}

func escalationFixture(t *testing.T, lead []object) (*issueFixture, string, string) {
	f := newIssueFixture(t, map[string]any{
		"Kai": [][]object{lead},
		"Dev": [][]object{
			{{"mcp": "issue_create", "args": object{"title": "Call the API", "brief": "needs a key", "assignee": "Tess"}}},
			report(object{"status": "done"}),
		},
		"Tess": [][]object{report(object{"status": "blocked", "reason": "need the prod API key"}), report(object{"status": "done", "summary": "called"})},
	}, "Kai", "Dev", "Tess")
	if _, err := f.d.db.Exec("UPDATE agents SET data=json_set(data,'$.can_delegate',json('true')) WHERE id=?", f.agents["Dev"]); err != nil {
		t.Fatal(err)
	}
	goalID := f.goal("active")
	f.lead(goalID, "Kai")
	parent := f.issue(goalID, "build", "Dev", "read")
	f.start(goalID)
	return f, goalID, parent
}

func (f *issueFixture) blockedTransitions(goalID string) (n int) {
	f.t.Helper()
	if err := f.d.db.QueryRow("SELECT count(*) FROM activity WHERE entity='goal' AND entity_id=? AND json_extract(data,'$.to')='blocked'", goalID).Scan(&n); err != nil {
		f.t.Fatal(err)
	}
	return n
}

func (f *issueFixture) subOf(goalID string, agent string) object {
	f.t.Helper()
	issues, _ := f.d.db.List("issues", goalID)
	for _, j := range issues {
		if j["agent_id"] == f.agents[agent] {
			return j
		}
	}
	f.t.Fatalf("no issue for %s", agent)
	return nil
}

func TestBlockedSubIssueReachesUserOnceViaLead(t *testing.T) {
	f, goalID, parent := escalationFixture(t, report(object{"status": "blocked", "reason": "only the user has the prod API key"}))
	eventually(t, func() bool { return f.state("goals", goalID) == "blocked" })
	time.Sleep(150 * time.Millisecond)

	g, esc, child := f.data("goals", goalID), f.subOf(goalID, "Kai"), f.subOf(goalID, "Tess")
	if g["reason"] != "only the user has the prod API key" || esc["state"] != "blocked" || esc["escalates"] != child["id"] ||
		child["state"] != "blocked" || child["escalated"] != true || f.state("issues", parent) != "pending" {
		t.Fatalf("goal = %v\nescalation = %v\nsub-issue = %v", g, esc, child)
	}
	if n := f.blockedTransitions(goalID); n != 1 {
		t.Fatalf("goal blocked %d times, want one question", n)
	}
	runs := f.call("GET", "/issues/"+stringValue(esc["id"])+"/runs", nil, 200)["items"].([]any)
	if len(runs) != 1 || sub(runs[0].(map[string]any), "wake")["reason"] != "escalated" {
		t.Fatalf("lead runs = %v", runs)
	}

	f.call("POST", "/issues/"+stringValue(esc["id"])+"/retry", object{"answer": "the key is in the vault"}, 200)
	eventually(t, func() bool { return f.state("issues", parent) == "done" })
	if f.state("issues", stringValue(esc["id"])) != "cancelled" || f.state("issues", stringValue(child["id"])) != "done" || f.state("goals", goalID) == "blocked" {
		t.Fatalf("escalation = %v, sub-issue = %v, goal = %v", f.state("issues", stringValue(esc["id"])), f.state("issues", stringValue(child["id"])), f.state("goals", goalID))
	}
}

func TestLeadResolvesBlockedSubIssueWithoutBlockingGoal(t *testing.T) {
	f, goalID, parent := escalationFixture(t, report(object{"status": "done", "summary": "use key XYZ"}))
	eventually(t, func() bool { return f.state("issues", parent) == "done" })

	child := f.subOf(goalID, "Tess")
	if child["state"] != "done" || child["attempt"] != float64(1) || !strings.Contains(stringValue(child["brief"]), "Lead: use key XYZ") ||
		f.state("issues", stringValue(f.subOf(goalID, "Kai")["id"])) != "done" || f.blockedTransitions(goalID) != 0 {
		t.Fatalf("sub-issue = %v, goal blocked %d times", child, f.blockedTransitions(goalID))
	}
}

func TestCancelledSubIssueBlocksGoalWithReason(t *testing.T) {
	f := newIssueFixture(t, map[string]any{}, "Kai", "Tess")
	goalID := f.goal("active")
	parent := f.issue(goalID, "build", "Kai", "read", "sub")
	sub := f.issue(goalID, "sub", "Tess", "read")
	if _, err := f.d.db.Exec("UPDATE issues SET state='cancelled',data=json_set(data,'$.state','cancelled','$.parent_id',?) WHERE id=?", parent, sub); err != nil {
		t.Fatal(err)
	}
	f.start(goalID)
	eventually(t, func() bool { return f.state("goals", goalID) == "blocked" })
	if reason := stringValue(f.data("goals", goalID)["reason"]); !strings.Contains(reason, "was cancelled") {
		t.Fatalf("reason %q", reason)
	}
}
