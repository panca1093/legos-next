package handlers

import (
	"os/exec"
	"strings"
	"testing"
	"time"
)

// Build-order row 7: propose → go → issue → permission → issue_report → command check → review issue → met → merge.
func TestGoalLifecycleEndToEnd(t *testing.T) {
	plan := object{"title": "Add hello", "limits": object{"minutes": 5, "tokens": 1000},
		"checks": []object{{"kind": "command", "spec": object{"run": "test -f hello.txt"}}, {"kind": "review", "spec": object{"agent": "Iris"}}},
		"issues": []object{{"key": "implement", "agent": "Kai", "kind": "edit", "source": "repo", "title": "Write hello", "brief": "Create hello.txt", "blocked_by": []string{}}}}
	fakeScript(t, map[string]any{
		"Rhea": [][]object{{{"mcp": "goal_propose", "args": plan}}},
		"Kai": [][]object{{{"write": object{"path": "hello.txt", "content": "hi\n"}}, {"permission": object{"kind": "execute", "title": "printf hi"}},
			{"mcp": "issue_report", "args": object{"status": "done", "summary": "created"}}}},
		"Iris": [][]object{{{"mcp": "issue_report", "args": object{"status": "done", "summary": "looks fine", "verdict": "approve"}}}},
	})
	d, call := newAPI(t)
	git, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	repo := fixtureRepo(t, git)
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	spaceURL := "/spaces/" + stringValue(space["id"])
	var lead object
	for _, a := range []struct {
		name string
		lead bool
	}{{"Rhea", true}, {"Kai", false}, {"Iris", false}} {
		agent := call("POST", "/agents", object{"name": a.name, "role": "Dev", "engine_id": "eng_fake", "can_lead": a.lead}, 201)
		if a.lead {
			lead = agent
		}
	}
	call("POST", spaceURL+"/sources", object{"kind": "repo", "name": "repo", "path": repo}, 201)
	session := call("POST", spaceURL+"/sessions", object{"mode": "none", "lead_agent_id": lead["id"]}, 201)
	sessionURL := "/sessions/" + stringValue(session["id"])

	call("POST", sessionURL+"/messages", object{"text": "add hello.txt"}, 202)
	var goalID string
	eventually(t, func() bool {
		if items, _ := call("GET", spaceURL+"/goals", nil, 200)["items"].([]any); len(items) == 1 {
			goalID = stringValue(items[0].(map[string]any)["id"])
		}
		return goalID != ""
	})
	goalURL := "/goals/" + goalID
	eventually(t, func() bool { return call("GET", sessionURL, nil, 200)["busy"] == false })
	if answer := call("POST", sessionURL+"/messages", object{"text": "go"}, 202); answer["answered_card"] != goalID {
		t.Fatalf("go did not start the proposal: %v", answer)
	}

	answered := false
	eventually(t, func() bool {
		if !answered {
			if items, _ := call("GET", "/permissions", nil, 200)["items"].([]any); len(items) == 1 {
				call("POST", "/permissions/"+stringValue(items[0].(map[string]any)["id"])+"/answer", object{"option_id": "yes"}, 200)
				answered = true
			}
		}
		return call("GET", goalURL, nil, 200)["state"] == "met"
	})
	goalValue := call("GET", goalURL, nil, 200)
	for _, item := range goalValue["issues"].([]any) {
		issue := item.(map[string]any)
		if issue["status"] != "done" || issue["state"] != nil {
			t.Fatalf("public issue = %v", issue)
		}
		items := call("GET", "/issues/"+stringValue(issue["id"])+"/runs", nil, 200)["items"].([]any)
		if len(items) != 1 || items[0].(map[string]any)["state"] != "ended" {
			t.Fatalf("issue runs = %v", items)
		}
	}
	sha := stringValue(goalValue["candidate"].(map[string]any)["sha"])
	if sha == "" {
		t.Fatalf("met goal has no candidate sha: %v", goalValue)
	}
	for _, c := range goalValue["checks"].([]any) {
		if check := c.(map[string]any); check["state"] != "passed" || check["candidate_sha"] != sha {
			t.Fatalf("check not passed on the candidate: %v", check)
		}
	}
	call("POST", goalURL+"/merge", object{"strategy": "squash", "candidate_sha": sha}, 200)
	done := call("GET", goalURL, nil, 200)
	if done["state"] != "done" || done["outcome"] != "merged" {
		t.Fatalf("goal not merged: %v", done)
	}
	cmd := exec.Command(git, "show", "main:hello.txt")
	cmd.Dir = repo
	if out, err := cmd.CombinedOutput(); err != nil || !strings.Contains(string(out), "hi") {
		t.Fatalf("merged file missing on main: %v %s", err, out)
	}
	assertActivityMatchesEvents(t, d, call)
}

func assertActivityMatchesEvents(t *testing.T, d *Server, call func(string, string, any, int) object) {
	t.Helper()
	counts := []struct{ name, events, activity string }{
		{"goal", "SELECT count(*) FROM events WHERE topic LIKE 'space:%' AND type='goal.state_changed'", "SELECT count(*) FROM activity WHERE entity='goal' AND action IN ('goal.state_changed','goal.merged','goal.accepted')"},
		{"issue", "SELECT count(*) FROM events WHERE topic LIKE 'space:%' AND type='issue.state_changed'", "SELECT count(*) FROM activity WHERE action='issue.state_changed'"},
		{"permission requested", "SELECT count(*) FROM events WHERE topic='needs' AND type='permission.requested'", "SELECT count(*) FROM activity WHERE action='permission.requested'"},
		{"permission resolved", "SELECT count(*) FROM events WHERE topic='needs' AND type='permission.resolved'", "SELECT count(*) FROM activity WHERE action='permission.resolved'"},
	}
	for _, c := range counts {
		var events, activity int
		waitFor(t, 10*time.Second, func() bool {
			return d.db.QueryRow(c.events).Scan(&events) == nil && events > 0 && d.db.QueryRow(c.activity).Scan(&activity) == nil && events == activity
		})
		if events != activity || events == 0 {
			t.Fatalf("%s: %d state changes, %d activity rows", c.name, events, activity)
		}
	}
	rows, _ := call("GET", "/activity?limit=200", nil, 200)["items"].([]any)
	actions := map[string]string{}
	for _, item := range rows {
		row := item.(map[string]any)
		actor := stringValue(row["actor"])
		if actor != "you" && actor != "daemon" && !strings.HasPrefix(actor, "agent:") {
			t.Fatalf("activity row without a valid actor: %v", row)
		}
		actions[stringValue(row["action"])] = actor
	}
	for action, actor := range map[string]string{"goal.proposed": "agent:", "goal.merged": "you", "permission.resolved": "you", "check.updated": "daemon"} {
		if !strings.HasPrefix(actions[action], actor) || actions[action] == "" {
			t.Fatalf("%s actor = %q, all = %v", action, actions[action], actions)
		}
	}
}
