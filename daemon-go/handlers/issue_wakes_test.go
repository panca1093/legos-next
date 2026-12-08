package handlers

import (
	"context"
	"errors"
	"os"
	"testing"
	"time"

	"factory/internal/goal"
	"factory/internal/mcp"
)

func TestIssueCommentsCoalesceAfterRecovery(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "read", "Kai", "read")
	if _, err := f.d.moveIssue(issueID, goal.IssuePending, goal.IssueQueued, nil); err != nil {
		t.Fatal(err)
	}
	url := "/issues/" + issueID
	f.call("POST", url+"/comments", object{"body": "first context"}, 201)
	if err := f.d.exec.Recover(t.Context()); err != nil {
		t.Fatal(err)
	}
	time.Sleep(100 * time.Millisecond)
	f.call("POST", url+"/comments", object{"body": "second context"}, 201)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" || f.state("issues", issueID) == "failed" })
	if state := f.state("issues", issueID); state != "done" {
		t.Fatalf("issue = %v", f.data("issues", issueID))
	}
	runs := f.call("GET", url+"/runs", nil, 200)["items"].([]any)
	if len(runs) != 1 {
		t.Fatalf("runs = %v", runs)
	}
	wake := sub(runs[0].(map[string]any), "wake")
	comments := wake["comments"].([]any)
	if wake["reason"] != "comment" || len(comments) != 2 ||
		comments[0].(map[string]any)["body"] != "first context" || comments[1].(map[string]any)["body"] != "second context" {
		t.Fatalf("wake = %v", wake)
	}
}

func TestLateIssueCommentWakesFollowUp(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{
		{{"sleep_ms": 350}, {"usage": object{"totalTokens": 7}}, report(object{"status": "done"})[0]},
		{{"usage": object{"totalTokens": 11}}, report(object{"status": "done"})[0]},
	}}, "Kai")
	id := f.goal("active")
	issueID := f.issue(id, "read", "Kai", "read")
	url := "/issues/" + issueID
	f.start(id)
	eventually(t, func() bool {
		runs := f.call("GET", url+"/runs", nil, 200)["items"].([]any)
		return len(runs) == 1 && runs[0].(map[string]any)["wake"] != nil
	})
	f.call("POST", url+"/comments", object{"body": "late context"}, 201)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" || f.state("issues", issueID) == "failed" })
	if state := f.state("issues", issueID); state != "done" {
		t.Fatalf("issue = %v", f.data("issues", issueID))
	}
	runs := f.call("GET", url+"/runs", nil, 200)["items"].([]any)
	if len(runs) != 2 {
		t.Fatalf("runs = %v", runs)
	}
	for i, val := range runs {
		run := val.(map[string]any)
		if run["state"] != "ended" || run["stop_reason"] != "end_turn" || sub(run, "usage")["totalTokens"] != []float64{7, 11}[i] {
			t.Fatalf("turn evidence = %v", run)
		}
	}
	first, next := sub(runs[0].(map[string]any), "wake"), sub(runs[1].(map[string]any), "wake")
	if len(first["comments"].([]any)) != 0 || next["reason"] != "comment" || len(next["comments"].([]any)) != 1 {
		t.Fatalf("first wake = %v, next wake = %v", first, next)
	}
	eventually(t, func() bool {
		var starts, prompts, saved int
		return f.d.db.QueryRow("SELECT count(*) FROM frames WHERE session_id=? AND method='session/new'", f.session).Scan(&starts) == nil && starts == 1 &&
			f.d.db.QueryRow("SELECT count(*) FROM frames WHERE session_id=? AND method='session/prompt'", f.session).Scan(&prompts) == nil && prompts == 2 &&
			f.d.db.QueryRow("SELECT count(*) FROM engine_sessions WHERE session_id=?", f.session).Scan(&saved) == nil && saved == 0
	})
	f.call("POST", url+"/comments", object{"body": "closed bookkeeping"}, 201)
	if got := f.call("GET", url+"/runs", nil, 200)["items"].([]any); len(got) != 2 {
		t.Fatalf("terminal comment created a run: %v", got)
	}
}

func TestAssigneeCommentDoesNotWakeIssue(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	id := f.goal("active")
	issueID := f.issue(id, "read", "Kai", "read")
	comment, err := f.d.addIssueComment(issueID, "@Iris context", mcp.Session{AgentID: f.agents["Kai"], SpaceID: f.space})
	if err != nil || comment["author"] != "agent" {
		t.Fatalf("comment = %v, %v", comment, err)
	}
	if got := f.data("issues", issueID)["wake_comment_seq"]; got != nil {
		t.Fatalf("assignee comment caused wake %v", got)
	}
}

func TestRefusedIssueRunKeepsReason(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	if _, err := f.d.db.Exec("INSERT INTO engine_tests VALUES('eng_fake',0)"); err != nil {
		t.Fatal(err)
	}
	id := f.goal("active")
	issueID := f.issue(id, "read", "Kai", "read")
	f.start(id)
	eventually(t, func() bool { return f.state("issues", issueID) == "blocked" })
	issue := f.call("GET", "/issues/"+issueID, nil, 200)
	runs := f.call("GET", "/issues/"+issueID+"/runs", nil, 200)["items"].([]any)
	if issue["reason"] != "the engine's last test failed" || len(runs) != 1 || runs[0].(map[string]any)["state"] != "refused" {
		t.Fatalf("issue = %v, runs = %v", issue, runs)
	}
}

func TestEngineAdmissionCapsLiveProcesses(t *testing.T) {
	d, _ := newAPI(t)
	var releases []func()
	for i := 0; i < cap(d.engineSlots); i++ {
		release, err := d.acquireEngineSlot(t.Context())
		if err != nil {
			t.Fatal(err)
		}
		releases = append(releases, release)
	}
	ctx, cancel := context.WithTimeout(t.Context(), 30*time.Millisecond)
	defer cancel()
	if release, err := d.acquireEngineSlot(ctx); !errors.Is(err, context.DeadlineExceeded) {
		if release != nil {
			release()
		}
		t.Fatalf("capacity produced %v", err)
	}
	for _, release := range releases {
		release()
	}
	release, err := d.acquireEngineSlot(t.Context())
	if err != nil {
		t.Fatal(err)
	}
	release()
}

func TestIssueRetryUsesUpdatedEngine(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{
		report(object{"status": "blocked", "reason": "needs input"}),
	}}, "Kai")
	engine := f.d.engines["eng_fake"]
	engine.Key = "fake_alternate"
	f.d.engines[engine.ID()] = engine
	goalID := f.goal("active")
	issueID := f.issue(goalID, "read", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool {
		return f.state("issues", issueID) == "blocked" && f.state("goals", goalID) == "blocked"
	})
	if _, err := f.d.db.Exec("UPDATE agents SET data=json_set(data,'$.engine_id',?) WHERE id=?", engine.ID(), f.agents["Kai"]); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(os.Getenv("LEGOS_FAKE_SCRIPT"),
		[]byte(encode(map[string]any{"Kai": [][]object{report(object{"status": "done"})}})), 0o600); err != nil {
		t.Fatal(err)
	}
	f.call("POST", "/issues/"+issueID+"/retry", object{"answer": "use the updated engine"}, 200)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" })
	eventually(t, func() bool {
		var launches int
		return f.d.db.QueryRow("SELECT count(*) FROM frames WHERE session_id=? AND method='session/new'", f.session).Scan(&launches) == nil && launches == 2
	})
}
