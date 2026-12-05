package handlers

import (
	"errors"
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
