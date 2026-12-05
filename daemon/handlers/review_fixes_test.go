package handlers

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"

	"factory/internal/goal"
)

func passedCheck() object {
	c := chk("command", object{"run": "true"})
	c["state"] = "passed"
	return c
}

// A reopen that lands while the merge is mid-Git must wait, then lose: the goal ends merged, never half merged.
func TestReopenWaitsForMergeInProgress(t *testing.T) {
	f := newCfix(t)
	id, sha := f.newGoal("met", true, passedCheck())
	realGit, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	shim := t.TempDir()
	script := "#!/bin/sh\ncase \"$*\" in *\"merge --squash\"*) sleep 1;; esac\nexec " + realGit + " \"$@\"\n"
	if err := os.WriteFile(filepath.Join(shim, "git"), []byte(script), 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", shim+string(os.PathListSeparator)+os.Getenv("PATH"))
	merged := make(chan struct{})
	go func() {
		defer close(merged)
		f.call("POST", "/goals/"+id+"/merge", object{"strategy": "squash", "candidate_sha": sha}, 200)
	}()
	time.Sleep(300 * time.Millisecond)
	f.call("POST", "/goals/"+id+"/reopen", object{"brief": "more"}, 409)
	<-merged
	if g := f.get("goals", id); g["state"] != "done" || g["outcome"] != "merged" {
		t.Fatalf("goal not merged: %v", g)
	}
	if len(f.ex.issues()) != 0 {
		t.Fatal("reopen queued a issue for a merged goal")
	}
}

// A cancelled goal stops its in-flight check and records it as cancelled.
func TestCancelStopsRunningCheck(t *testing.T) {
	f := newCfix(t)
	started := make(chan struct{})
	slow := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		close(started)
		<-r.Context().Done()
	}))
	defer slow.Close()
	probe := chk("http", object{"method": "GET", "url": slow.URL, "expect_status": 200})
	id, _ := f.newGoal("checking", true, probe)
	f.d.exec = f.real
	done := make(chan struct{})
	go func() {
		defer close(done)
		f.d.checker.RunAll(context.Background(), id)
	}()
	<-started
	f.call("POST", "/goals/"+id+"/cancel", nil, 202)
	select {
	case <-done:
	case <-time.After(3 * time.Second):
		t.Fatal("check kept running after the goal was cancelled")
	}
	if got := f.get("checks", stringValue(probe["id"]))["state"]; got != "cancelled" {
		t.Fatalf("check is %v, want cancelled", got)
	}
}

// A goal with no candidate (read-only research) settles to met so it can be accepted.
func TestGoalWithoutCandidateReachesAccept(t *testing.T) {
	f := newCfix(t)
	id, _ := f.newGoal("checking", false)
	f.d.checker.RunAll(t.Context(), id)
	if f.goalState(id) != "met" {
		t.Fatalf("goal is %s, want met", f.goalState(id))
	}
	f.call("POST", "/goals/"+id+"/accept", nil, 200)
	if g := f.get("goals", id); g["state"] != "done" || g["outcome"] != "accepted" {
		t.Fatalf("not accepted: %v", g)
	}
}

// After a restart, a goal interrupted while checking is blocked and its running review check is failed.
func TestRecoverBlocksGoalInterruptedDuringReview(t *testing.T) {
	f := newCfix(t)
	review := chk("review", object{"agent": "Kai"})
	review["state"] = "running"
	id, _ := f.newGoal("checking", true, review)
	issue := object{"id": "issue_rev", "goal_id": id, "space_id": f.space, "kind": "review", "agent_id": f.agent, "state": "running", "attempt": 0}
	f.exec("INSERT INTO issues(id,parent,state,data) VALUES('issue_rev',?,'running',?)", id, encode(issue))
	review["spec"].(object)["issue_id"] = "issue_rev"
	f.exec("UPDATE checks SET data=? WHERE id=?", encode(review), review["id"])
	f.d.exec = f.real
	if err := f.d.exec.Recover(t.Context()); err != nil {
		t.Fatal(err)
	}
	if f.goalState(id) != "blocked" || f.get("issues", "issue_rev")["state"] != "failed" || f.get("checks", stringValue(review["id"]))["state"] != "failed" {
		t.Fatalf("not reconciled: goal=%s issue=%v check=%v", f.goalState(id), f.get("issues", "issue_rev")["state"], f.get("checks", stringValue(review["id"]))["state"])
	}
}

func TestRecoverResumesQueuedReviewOfCheckedCandidate(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{
		report(object{"status": "done", "verdict": "approve"}),
	}})
	f := newCfix(t)
	review := chk("review", object{"agent": "Kai"})
	review["state"] = "running"
	id, sha := f.newGoal("checking", true, passedCheck(), review)
	issueID := newID("iss")
	issue := object{"id": issueID, "goal_id": id, "space_id": f.space, "kind": "review", "agent_id": f.agent, "state": "queued"}
	f.exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,'queued',?)", issueID, id, encode(issue))
	review["candidate_sha"], review["spec"].(object)["issue_id"] = sha, issueID
	f.exec("UPDATE checks SET data=? WHERE id=?", encode(review), review["id"])
	f.d.exec = f.real
	if err := f.d.exec.Recover(t.Context()); err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool { return f.goalState(id) == "met" })
	if check := f.get("checks", stringValue(review["id"])); check["state"] != "passed" || check["candidate_sha"] != sha {
		t.Fatalf("resumed review = %v", check)
	}
}

// The reviewer runs in a detached checkout of the sha the checks approved: later candidate edits are invisible and its own writes are discarded.
func TestReviewRunsAtPinnedShaInThrowawayCheckout(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{
		{"absent": "late.txt"}, {"write": object{"path": "scratch.txt", "content": "x"}},
		{"mcp": "issue_report", "args": object{"status": "done", "summary": "ok", "verdict": "approve"}}}}})
	f := newCfix(t)
	f.d.exec = f.real
	id, sha := f.newGoal("checking", true)
	wt := stringValue(f.get("worktrees", stringValue(sub(f.get("goals", id), "candidate")["worktree_id"]))["path"])
	if err := os.WriteFile(filepath.Join(wt, "late.txt"), []byte("later"), 0o600); err != nil {
		t.Fatal(err)
	}
	gitIn(t, wt, "add", "late.txt")
	gitIn(t, wt, "commit", "-m", "late edit")
	issueID, err := f.d.exec.AddIssue(t.Context(), id, goal.IssueSpec{Key: "rev", Agent: "Kai", Kind: "review", Source: f.src, Title: "Review", Brief: "look at " + sha})
	if err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool {
		return f.get("issues", issueID)["state"] == "done" || f.get("issues", issueID)["state"] == "failed"
	})
	if got := f.get("issues", issueID); got["state"] != "done" {
		t.Fatalf("review issue %v: %v", got["state"], got["reason"])
	}
	if _, err := os.Stat(filepath.Join(wt, "scratch.txt")); err == nil {
		t.Fatal("reviewer wrote into the candidate worktree")
	}
	eventually(t, func() bool {
		left, err := filepath.Glob(filepath.Join(f.d.root, "worktrees", "rev_*"))
		return err == nil && len(left) == 0
	})
}

func TestReadOnlyRejectsMutatingPermissions(t *testing.T) {
	params := json.RawMessage(`{"toolCall":{"kind":"execute"},"options":[{"optionId":"y","kind":"allow_once"},{"optionId":"n","kind":"reject_once"}]}`)
	if got, ok := readOnlyReject(true, params); !ok || encode(got) != `{"outcome":{"optionId":"n","outcome":"selected"}}` {
		t.Fatalf("mutating request not rejected: %v %v", got, ok)
	}
	if _, ok := readOnlyReject(true, json.RawMessage(`{"toolCall":{"kind":"read"},"options":[]}`)); ok {
		t.Fatal("read request must pass through")
	}
	if _, ok := readOnlyReject(false, params); ok {
		t.Fatal("edit issues must not auto-reject")
	}
}
