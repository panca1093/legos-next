package handlers

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"testing"

	"factory/internal/goal"
)

type fakeExec struct {
	goal.Nop
	d       *Server
	mu      sync.Mutex
	added   []goal.IssueSpec
	started []string
}

func (f *fakeExec) AddIssue(_ context.Context, goalID string, spec goal.IssueSpec) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.added = append(f.added, spec)
	id := fmt.Sprintf("issue_fake%d", len(f.added))
	issue := object{"id": id, "goal_id": goalID, "kind": spec.Kind, "state": "running"}
	_, err := f.d.db.Exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,?,?)", id, goalID, "running", encode(issue))
	return id, err
}

func (f *fakeExec) Start(_ context.Context, id string) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.started = append(f.started, id)
	return nil
}

func (f *fakeExec) issues() []goal.IssueSpec {
	f.mu.Lock()
	defer f.mu.Unlock()
	return append([]goal.IssueSpec(nil), f.added...)
}

type cfix struct {
	t                         *testing.T
	d                         *Server
	call                      func(method, path string, input any, want int) object
	ex                        *fakeExec
	repo, space, session, src string
	agent                     string
	real                      goal.Executor
}

func gitIn(t *testing.T, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
	cmd.Dir = dir
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v: %s", args, err, out)
	}
	return strings.TrimSpace(string(out))
}

func newCfix(t *testing.T) *cfix {
	d, call := newAPI(t)
	git, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	f := &cfix{t: t, d: d, call: call, ex: &fakeExec{d: d}, repo: fixtureRepo(t, git)}
	f.real, d.exec = d.exec, f.ex
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)
	source := call("POST", "/spaces/"+stringValue(space["id"])+"/sources", object{"kind": "repo", "name": "r", "path": f.repo}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	f.space, f.agent, f.src, f.session = stringValue(space["id"]), stringValue(agent["id"]), stringValue(source["id"]), stringValue(session["id"])
	return f
}

func chk(kind string, spec object) object {
	return object{"id": newID("chk"), "kind": kind, "spec": spec, "state": "pending", "candidate_sha": nil, "evidence": ""}
}

func (f *cfix) exec(query string, args ...any) {
	f.t.Helper()
	if _, err := f.d.db.Exec(query, args...); err != nil {
		f.t.Fatal(err)
	}
}

func (f *cfix) get(table, id string) object {
	f.t.Helper()
	v, err := f.d.db.Get(table, id)
	if err != nil {
		f.t.Fatal(err)
	}
	return v
}

// newGoal inserts a goal with a real candidate worktree holding a committed feature.txt; a check already passed gets the candidate sha.
func (f *cfix) newGoal(state string, candidate bool, checks ...object) (id, sha string) {
	id = newID("gol")
	g := object{"id": id, "space_id": f.space, "session_id": f.session, "title": "Add feature", "state": state, "fix_rounds": 0, "limits": object{"minutes": 10, "tokens": 1000}}
	if candidate {
		tree, wt := newID("wt"), ""
		wt = filepath.Join(f.d.root, "worktrees", tree)
		branch := "goal/" + id + "-add-feature"
		gitIn(f.t, f.repo, "worktree", "add", "-b", branch, wt)
		if err := os.WriteFile(filepath.Join(wt, "feature.txt"), []byte("feature"), 0o600); err != nil {
			f.t.Fatal(err)
		}
		gitIn(f.t, wt, "add", "feature.txt")
		gitIn(f.t, wt, "commit", "-m", "feature")
		sha = gitIn(f.t, wt, "rev-parse", "HEAD")
		f.exec("INSERT INTO worktrees(id,parent,data) VALUES(?,?,?)", tree, f.src, encode(object{"id": tree, "source_id": f.src, "branch": branch, "path": wt, "state": "active"}))
		g["candidate"] = object{"source_id": f.src, "worktree_id": tree, "sha": sha, "merged_commit": nil}
	}
	f.exec("INSERT INTO goals(id,parent,state,data) VALUES(?,?,?,?)", id, f.space, state, encode(g))
	issue := object{"id": newID("iss"), "goal_id": id, "kind": "edit", "agent_id": f.agent, "state": "done"}
	f.exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,'done',?)", issue["id"], id, encode(issue))
	for _, c := range checks {
		c["goal_id"] = id
		if c["state"] == "passed" {
			c["candidate_sha"] = sha
		}
		f.exec("INSERT INTO checks(id,parent,state,data) VALUES(?,?,?,?)", c["id"], id, c["state"], encode(c))
	}
	return id, sha
}

func (f *cfix) setState(id, state string) {
	f.exec("UPDATE goals SET state=?,data=json_set(data,'$.state',?) WHERE id=?", state, state, id)
}

func (f *cfix) goalState(id string) string { return stringValue(f.get("goals", id)["state"]) }

func TestChecksPassGoalMet(t *testing.T) {
	f := newCfix(t)
	ok := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {}))
	defer ok.Close()
	command, probe := chk("command", object{"run": "test -f feature.txt && echo hi"}), chk("http", object{"method": "GET", "url": ok.URL, "expect_status": 200})
	id, sha := f.newGoal("checking", true, command, probe)
	f.d.checker.RunAll(t.Context(), id)
	if f.goalState(id) != "met" {
		t.Fatalf("goal is %s, want met", f.goalState(id))
	}
	for _, c := range []object{command, probe} {
		got := f.get("checks", stringValue(c["id"]))
		if got["state"] != "passed" || got["candidate_sha"] != sha {
			t.Fatalf("check not passed on the candidate: %v", got)
		}
	}
	if !strings.Contains(stringValue(f.get("checks", stringValue(command["id"]))["evidence"]), "hi") {
		t.Fatal("evidence missing command output")
	}
	if left, _ := filepath.Glob(filepath.Join(f.d.root, "worktrees", "chk_*")); len(left) != 0 {
		t.Fatalf("disposable worktrees left behind: %v", left)
	}
	var events, cards int
	f.d.db.QueryRow("SELECT count(*) FROM events WHERE type='check.updated' AND topic=?", "goal:"+id).Scan(&events)
	f.d.db.QueryRow("SELECT count(*) FROM messages WHERE session_id=? AND data LIKE '%goal_met%'", f.session).Scan(&cards)
	if events < 6 || cards != 1 {
		t.Fatalf("want check events and one goal_met card, got %d events %d cards", events, cards)
	}
}

func TestFailedCheckAutoFixThenBlocked(t *testing.T) {
	f := newCfix(t)
	bad := chk("command", object{"run": "echo broken; exit 1"})
	id, _ := f.newGoal("checking", true, bad)
	for round := 1; round <= 2; round++ {
		f.d.checker.RunAll(t.Context(), id)
		g := f.get("goals", id)
		if g["state"] != "active" || num(g["fix_rounds"]) != round {
			t.Fatalf("round %d: goal %v rounds %v", round, g["state"], g["fix_rounds"])
		}
		issue := f.ex.issues()[round-1]
		if issue.Kind != "edit" || issue.Agent != "Kai" || !strings.Contains(issue.Brief, "broken") {
			t.Fatalf("unexpected fix issue: %+v", issue)
		}
		f.setState(id, "checking")
	}
	f.d.checker.RunAll(t.Context(), id)
	g := f.get("goals", id)
	if g["state"] != "blocked" || g["reason"] != "auto-fix rounds used up" || len(f.ex.issues()) != 2 {
		t.Fatalf("want blocked after two rounds: %v", g)
	}
}

func TestCommandEnvTimeoutAndNonLoopback(t *testing.T) {
	t.Setenv("LEGOS_SECRET", "hunter2")
	f := newCfix(t)
	env := chk("command", object{"run": "echo \"[$LEGOS_SECRET]\""})
	slow := chk("command", object{"run": "sleep 20", "timeout_s": 1})
	remote := chk("http", object{"method": "GET", "url": "http://example.com/", "expect_status": 200})
	empty := chk("command", object{"cmd": "go test ./..."})
	id, _ := f.newGoal("checking", true, env)
	f.d.checker.RunAll(t.Context(), id)
	if ev := stringValue(f.get("checks", stringValue(env["id"]))["evidence"]); !strings.Contains(ev, "[]") || strings.Contains(ev, "hunter2") {
		t.Fatalf("secret leaked into the check environment: %q", ev)
	}
	for _, c := range []object{slow, remote, empty} {
		id, _ := f.newGoal("checking", true, c)
		f.d.checker.RunAll(t.Context(), id)
		got := f.get("checks", stringValue(c["id"]))
		if got["state"] != "failed" {
			t.Fatalf("want failed: %v", got)
		}
		want := map[string]string{"command": "timed out", "http": "loopback"}[stringValue(c["kind"])]
		if c["id"] == empty["id"] {
			want = "no command"
		}
		if !strings.Contains(stringValue(got["evidence"]), want) {
			t.Fatalf("evidence %q lacks %q", got["evidence"], want)
		}
	}
}

func reviewGoal(f *cfix) (id, issueID string, review object) {
	review = chk("review", object{"agent": "Rex"})
	id, _ = f.newGoal("checking", true, chk("command", object{"run": "true"}), review)
	f.d.checker.RunAll(f.t.Context(), id)
	issues := f.ex.issues()
	last := issues[len(issues)-1]
	if f.goalState(id) != "checking" || last.Kind != "review" || last.Agent != "Rex" {
		f.t.Fatalf("want a review issue and a checking goal: %v %+v", f.goalState(id), last)
	}
	issueID = stringValue(sub(f.get("checks", stringValue(review["id"])), "spec")["issue_id"])
	if issueID == "" {
		f.t.Fatal("check did not record the review issue")
	}
	return id, issueID, review
}

func (f *cfix) report(issueID, verdict string, notes ...object) {
	issue := f.get("issues", issueID)
	issue["state"], issue["report"], issue["review_notes"] = "done", object{"status": "done", "summary": "looked", "verdict": verdict}, notes
	f.exec("UPDATE issues SET state='done',data=? WHERE id=?", encode(issue), issueID)
}

func TestReviewApproveMeetsGoal(t *testing.T) {
	f := newCfix(t)
	id, issueID, review := reviewGoal(f)
	f.report(issueID, "approve", object{"id": "n1", "file": "a.go", "line": 1, "text": "nit", "state": "open"})
	f.d.checker.IssueEnded(t.Context(), id, issueID)
	if f.goalState(id) != "met" || f.get("checks", stringValue(review["id"]))["state"] != "passed" {
		t.Fatal("approve with notes must meet the goal")
	}
	var cards int
	f.d.db.QueryRow("SELECT count(*) FROM messages WHERE session_id=? AND data LIKE '%\"review\"%'", f.session).Scan(&cards)
	if cards != 1 {
		t.Fatalf("want one review card, got %d", cards)
	}
}

func TestReviewChangesResolveNotes(t *testing.T) {
	f := newCfix(t)
	id, issueID, review := reviewGoal(f)
	f.report(issueID, "changes", object{"id": "n1", "file": "a.go", "line": 3, "text": "rename", "state": "open"}, object{"id": "n2", "file": "b.go", "line": 4, "text": "typo", "state": "open"})
	f.d.checker.IssueEnded(t.Context(), id, issueID)
	if f.goalState(id) != "checking" || f.get("checks", stringValue(review["id"]))["state"] != "failed" {
		t.Fatal("changes must fail the review check and leave the goal checking")
	}
	noteState := func(n int) any {
		return f.get("issues", issueID)["review_notes"].([]any)[n].(map[string]any)["state"]
	}
	if noteState(0) != "open" {
		t.Fatal("notes must stay open")
	}
	base := "/goals/" + id + "/review-notes/"
	f.call("POST", base+"n2/resolve", object{"action": "accept"}, 200)
	if noteState(1) != "accepted" || f.goalState(id) != "checking" {
		t.Fatal("accepting one of two notes must not settle the goal")
	}
	before := len(f.ex.issues())
	f.call("POST", base+"n1/resolve", object{"action": "fix"}, 200)
	issues := f.ex.issues()
	if len(issues) != before+1 || issues[before].Kind != "edit" || issues[before].Agent != "Kai" || noteState(0) != "fix" || f.goalState(id) != "active" {
		t.Fatalf("fix must queue an edit issue and reactivate the goal: %+v %v", issues, f.goalState(id))
	}
}

func TestReviewAcceptAllNotesMeetsGoal(t *testing.T) {
	f := newCfix(t)
	id, issueID, _ := reviewGoal(f)
	f.report(issueID, "changes", object{"id": "n1", "file": "a.go", "line": 3, "text": "rename", "state": "open"})
	f.d.checker.IssueEnded(t.Context(), id, issueID)
	f.call("POST", "/goals/"+id+"/review-notes/n1/resolve", object{"action": "accept"}, 200)
	if f.goalState(id) != "met" {
		t.Fatalf("goal is %s, want met", f.goalState(id))
	}
}

func TestMergeSquash(t *testing.T) {
	f := newCfix(t)
	id, sha := f.newGoal("met", true, func() object { c := chk("command", object{"run": "true"}); c["state"] = "passed"; return c }())
	url := "/goals/" + id + "/merge"
	wtPath := stringValue(f.get("worktrees", stringValue(sub(f.get("goals", id), "candidate")["worktree_id"]))["path"])
	f.call("POST", url, object{"strategy": "squash", "candidate_sha": "deadbeef"}, 409)
	dirty := filepath.Join(f.repo, "dirty.txt")
	if err := os.WriteFile(dirty, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	f.call("POST", url, object{"strategy": "squash", "candidate_sha": sha}, 409)
	os.Remove(dirty)
	f.call("POST", "/goals/"+id+"/accept", nil, 409)
	got := f.call("POST", url, object{"strategy": "squash", "candidate_sha": sha}, 200)
	g := f.get("goals", id)
	if g["state"] != "done" || g["outcome"] != "merged" || g["closed_at"] == nil || stringValue(got["commit"]) != stringValue(sub(g, "candidate")["merged_commit"]) {
		t.Fatalf("goal not merged: %v", g)
	}
	if subject := gitIn(t, f.repo, "log", "-1", "--format=%an %s"); subject != "Legos Add feature" {
		t.Fatalf("unexpected squash commit: %q", subject)
	}
	if _, err := os.Stat(filepath.Join(f.repo, "feature.txt")); err != nil {
		t.Fatal("merged file missing from the base checkout")
	}
	if _, err := os.Stat(wtPath); err == nil {
		t.Fatal("candidate worktree directory still exists")
	}
	var left int
	f.d.db.QueryRow("SELECT count(*) FROM worktrees WHERE parent=?", f.src).Scan(&left)
	if left != 0 || strings.Contains(gitIn(t, f.repo, "worktree", "list"), "wt_") {
		t.Fatal("candidate worktree not removed")
	}
}

func TestMergeRefusesStaleChecks(t *testing.T) {
	f := newCfix(t)
	stale := chk("command", object{"run": "true"})
	stale["state"] = "passed"
	id, sha := f.newGoal("met", true, stale)
	f.exec("UPDATE checks SET data=json_set(data,'$.candidate_sha','old') WHERE id=?", stale["id"])
	f.call("POST", "/goals/"+id+"/merge", object{"strategy": "squash", "candidate_sha": sha}, 409)
}

func TestAcceptNoCandidate(t *testing.T) {
	f := newCfix(t)
	id, _ := f.newGoal("met", false)
	got := f.call("POST", "/goals/"+id+"/accept", nil, 200)
	if sub(got, "goal")["state"] != "done" || sub(got, "goal")["outcome"] != "accepted" {
		t.Fatalf("unexpected accept: %v", got)
	}
}

func TestTextMergeIt(t *testing.T) {
	f := newCfix(t)
	passed := chk("command", object{"run": "true"})
	passed["state"] = "passed"
	id, _ := f.newGoal("met", true, passed)
	other, _ := f.newGoal("met", false)
	ask := func(text string) bool { _, answered, _ := f.d.checkAnswer(f.session, text, ""); return answered }
	if ask("merge it") || f.goalState(id) != "met" {
		t.Fatal("two met goals must not be answered by text")
	}
	f.setState(other, "done")
	if ask("accept") {
		t.Fatal("accept must not answer a goal with a candidate")
	}
	if answer := f.call("POST", "/sessions/"+f.session+"/messages", object{"text": "merge it"}, 202); answer["answered_card"] != id {
		t.Fatalf("text did not answer the met goal: %v", answer)
	}
	eventually(t, func() bool {
		var left int
		f.d.db.QueryRow("SELECT count(*) FROM worktrees WHERE parent=?", f.src).Scan(&left)
		return f.goalState(id) == "done" && left == 0
	})
}

func TestReopenLimitsRerun(t *testing.T) {
	f := newCfix(t)
	id, _ := f.newGoal("met", true)
	f.call("POST", "/goals/"+id+"/reopen", object{"brief": "also do X"}, 200)
	if issues := f.ex.issues(); len(issues) != 1 || issues[0].Agent != "Kai" || issues[0].Brief != "also do X" || f.goalState(id) != "active" {
		t.Fatalf("reopen: %+v %s", f.ex.issues(), f.goalState(id))
	}
	f.call("POST", "/goals/"+id+"/limits", object{"minutes": 20}, 409)
	f.setState(id, "blocked")
	got := f.call("POST", "/goals/"+id+"/limits", object{"minutes": 5, "tokens": 5000}, 200)
	if limits := sub(got, "limits"); num(limits["minutes"]) != 10 || num(limits["tokens"]) != 5000 || len(f.ex.started) != 1 || f.goalState(id) != "active" {
		t.Fatalf("limits: %v %v", got, f.ex.started)
	}
	probe := chk("command", object{"run": "true"})
	met, _ := f.newGoal("met", true, probe)
	f.call("POST", "/checks/"+stringValue(probe["id"])+"/rerun", nil, 202)
	eventually(t, func() bool {
		return f.goalState(met) == "met" && f.get("checks", stringValue(probe["id"]))["state"] == "passed"
	})
}

func TestRecoverKeepsResumingAfterAGoalCannotStart(t *testing.T) {
	f := newCfix(t)
	stuck, _ := f.newGoal("active", false)
	resumable, _ := f.newGoal("active", true, chk("command", object{"run": "true"}))
	f.d.exec = f.real
	if err := f.d.exec.Recover(t.Context()); err != nil {
		t.Fatal(err)
	}
	if got := f.get("goals", stuck); got["state"] != "blocked" || !strings.Contains(stringValue(got["reason"]), "repo") {
		t.Fatalf("stuck goal = %v %v", got["state"], got["reason"])
	}
	eventually(t, func() bool { return f.goalState(resumable) != "active" })
}
