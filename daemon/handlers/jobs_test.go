package handlers

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"factory/internal/goal"
	"factory/internal/mcp"
)

type fakeChecker struct {
	d      *Server
	mu     sync.Mutex
	runAll []object
	ended  []string
}

func (c *fakeChecker) RunAll(_ context.Context, id string) {
	g, _ := c.d.db.Get("goals", id)
	c.mu.Lock()
	c.runAll = append(c.runAll, g)
	c.mu.Unlock()
}

func (c *fakeChecker) JobEnded(_ context.Context, _, jobID string) {
	c.mu.Lock()
	c.ended = append(c.ended, jobID)
	c.mu.Unlock()
}

func (c *fakeChecker) calls() (int, []string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	return len(c.runAll), slices.Clone(c.ended)
}

type jobFixture struct {
	t       *testing.T
	d       *Server
	call    func(method, path string, input any, want int) object
	checker *fakeChecker
	space   string
	session string
	source  string
	agents  map[string]string
}

func newJobFixture(t *testing.T, script any, names ...string) *jobFixture {
	t.Helper()
	fakeScript(t, script)
	git, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	d, call := newAPI(t)
	f := &jobFixture{t: t, d: d, call: call, agents: map[string]string{}, checker: &fakeChecker{d: d}}
	d.checker = f.checker
	f.space = stringValue(call("POST", "/spaces", object{"name": "s"}, 201)["id"])
	for _, name := range names {
		f.agents[name] = stringValue(call("POST", "/agents", object{"name": name, "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)["id"])
	}
	f.source = stringValue(call("POST", "/spaces/"+f.space+"/sources", object{"kind": "repo", "name": "r", "path": fixtureRepo(t, git), "base_branch": "main"}, 201)["id"])
	f.session = stringValue(call("POST", "/spaces/"+f.space+"/sessions", object{"mode": "none", "lead_agent_id": f.agents[names[0]]}, 201)["id"])
	return f
}

func (f *jobFixture) goal(state string) string {
	f.t.Helper()
	id := newID("gol")
	value := object{"id": id, "space_id": f.space, "session_id": f.session, "title": "Add healthz", "state": state,
		"limits": object{"minutes": 30}, "used": object{"minutes": 0, "tokens": 0}, "started_at": timestamp(), "candidate": nil}
	f.insert("goals", id, f.space, state, value)
	check := object{"id": newID("chk"), "goal_id": id, "kind": "command", "state": "pending", "spec": object{"cmd": "go test ./..."}}
	f.insert("checks", stringValue(check["id"]), id, "pending", check)
	return id
}

func (f *jobFixture) job(goalID, key, agent, kind string, needs ...string) string {
	f.t.Helper()
	id := newID("job")
	if needs == nil {
		needs = []string{}
	}
	value := object{"id": id, "goal_id": goalID, "space_id": f.space, "key": key, "agent_id": f.agents[agent], "kind": kind, "title": key, "brief": "do " + key,
		"needs": needs, "source_id": f.source, "worktree_id": nil, "state": "pending", "reason": nil, "attempt": 0, "report": nil, "review_notes": []object{}}
	f.insert("jobs", id, goalID, "pending", value)
	return id
}

func (f *jobFixture) insert(table, id, parent, state string, value object) {
	f.t.Helper()
	if _, err := f.d.db.Exec("INSERT INTO "+table+"(id,parent,state,data) VALUES(?,?,?,?)", id, parent, state, encode(value)); err != nil {
		f.t.Fatal(err)
	}
}

func (f *jobFixture) state(table, id string) string {
	var s string
	_ = f.d.db.QueryRow("SELECT state FROM "+table+" WHERE id=?", id).Scan(&s)
	return s
}

func (f *jobFixture) start(goalID string) {
	f.t.Helper()
	if err := f.d.exec.Start(f.d.ctx, goalID); err != nil {
		f.t.Fatal(err)
	}
}

func (f *jobFixture) data(table, id string) object {
	v, err := f.d.db.Get(table, id)
	if err != nil {
		f.t.Fatal(err)
	}
	return v
}

func report(args object) []object { return []object{{"mcp": "job_report", "args": args}} }

func TestJobRunsCommitsCandidateAndStartsChecks(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{{
		{"write": object{"path": "a.txt", "content": "hi"}}, {"permission": object{"kind": "execute", "title": "go test"}}, report(object{"status": "done", "summary": "ok"})[0]}}}, "Kai")
	goalID := f.goal("active")
	jobID := f.job(goalID, "implement", "Kai", "edit")
	f.start(goalID)

	var permission object
	eventually(t, func() bool {
		items, _ := f.call("GET", "/permissions", nil, 200)["items"].([]any)
		if len(items) != 1 {
			return false
		}
		permission, _ = items[0].(map[string]any)
		return f.state("jobs", jobID) == "awaiting_permission"
	})
	if permission["job_id"] != jobID {
		t.Fatalf("permission job_id = %v", permission["job_id"])
	}
	f.call("POST", "/permissions/"+stringValue(permission["id"])+"/answer", object{"option_id": "yes"}, 200)
	eventually(t, func() bool { return f.state("goals", goalID) == "checking" && f.state("jobs", jobID) == "done" })
	eventually(t, func() bool { n, _ := f.checker.calls(); return n == 1 })
	eventually(t, func() bool {
		var total, agentSpans int
		err := f.d.db.QueryRow(`SELECT COUNT(*), COUNT(CASE WHEN agent_id=? THEN 1 END)
			FROM spans WHERE session_id=? AND name IN ('spawn','initialize')`, f.agents["Kai"], f.session).Scan(&total, &agentSpans)
		return err == nil && total == 2 && agentSpans == 2
	})

	candidate := f.data("goals", goalID)["candidate"].(map[string]any)
	sha := stringValue(candidate["sha"])
	if sha == "" || f.checker.runAll[0]["candidate"].(map[string]any)["sha"] != sha {
		t.Fatalf("candidate sha %q not recorded before RunAll", sha)
	}
	tree := f.data("worktrees", stringValue(candidate["worktree_id"]))
	cmd := exec.Command("git", "show", "--stat", "--format=%an %s", sha)
	cmd.Dir = stringValue(tree["path"])
	out, err := cmd.CombinedOutput()
	if err != nil || !strings.Contains(string(out), "a.txt") || !strings.Contains(string(out), "Legos legos: implement") {
		t.Fatalf("candidate commit: %v\n%s", err, out)
	}
	if !strings.HasPrefix(stringValue(tree["branch"]), "goal/"+goalID+"-add-healthz") {
		t.Fatalf("branch %v", tree["branch"])
	}
	if f.data("jobs", jobID)["worktree_id"] != tree["id"] {
		t.Fatal("edit job must point at the candidate worktree")
	}
}

func TestJobsRespectNeedsAndCandidateLease(t *testing.T) {
	step := func(file string) []object {
		return []object{{"write": object{"path": file, "content": file}}, {"sleep_ms": 150}, report(object{"status": "done"})[0]}
	}
	read := append([]object{{"absent": "a.txt"}}, step("c.txt")...)
	f := newJobFixture(t, map[string]any{"Kai": [][]object{step("a.txt")}, "Mia": [][]object{step("b.txt")}, "Iris": [][]object{read}}, "Kai", "Mia", "Iris")
	goalID := f.goal("active")
	a := f.job(goalID, "a", "Kai", "edit")
	b := f.job(goalID, "b", "Mia", "edit")
	c := f.job(goalID, "c", "Iris", "read", "a")
	f.start(goalID)
	eventually(t, func() bool {
		state := f.state("goals", goalID)
		return state == "checking" || state == "blocked"
	})
	if state := f.state("goals", goalID); state != "checking" {
		t.Fatalf("goal %s: read job %v", state, f.data("jobs", c))
	}
	rows, err := f.d.db.Query("SELECT data FROM events WHERE type='job.state_changed' AND topic=? ORDER BY seq", "goal:"+goalID)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	editing, doneA := map[string]bool{}, false
	for rows.Next() {
		var raw string
		_ = rows.Scan(&raw)
		var e struct {
			JobID string `json:"job_id"`
			To    string `json:"to"`
		}
		_ = json.Unmarshal([]byte(raw), &e)
		switch {
		case e.To == "starting" && e.JobID == c && !doneA:
			t.Fatal("c started before a was done")
		case e.To == "done" && e.JobID == a:
			doneA = true
		}
		if e.JobID == a || e.JobID == b {
			switch e.To {
			case "starting":
				editing[e.JobID] = true
			case "done":
				delete(editing, e.JobID)
			}
			if len(editing) > 1 {
				t.Fatal("two edit jobs held the candidate at once")
			}
		}
	}
	for _, id := range []string{a, b, c} {
		if f.state("jobs", id) != "done" {
			t.Fatalf("job %s is %s", id, f.state("jobs", id))
		}
	}
	if err := rows.Close(); err != nil {
		t.Fatal(err)
	}
	worktree := f.data("worktrees", stringValue(sub(f.data("goals", goalID), "candidate")["worktree_id"]))
	repo := f.data("sources", f.source)
	for _, dir := range []string{stringValue(repo["path"]), stringValue(worktree["path"])} {
		if _, err := os.Stat(filepath.Join(dir, "c.txt")); !os.IsNotExist(err) {
			t.Fatalf("read job left a file in %s: %v", dir, err)
		}
	}
}

func TestRecoverResumesQueuedJobs(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	goalID := f.goal("active")
	jobs := []string{f.job(goalID, "first", "Kai", "edit"), f.job(goalID, "second", "Kai", "edit")}
	for _, jobID := range jobs {
		if _, err := f.d.moveJob(jobID, goal.JobPending, goal.JobQueued, nil); err != nil {
			t.Fatal(err)
		}
	}
	if err := f.d.exec.(*executor).candidate(t.Context(), goalID); err != nil {
		t.Fatal(err)
	}
	if err := f.d.exec.Recover(t.Context()); err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool { return f.state("goals", goalID) == "checking" })
	for _, jobID := range jobs {
		if state := f.state("jobs", jobID); state != "done" {
			t.Fatalf("recovered job %s is %s", jobID, state)
		}
	}
}

func TestJobBlockedThenRetryWithAnswer(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "blocked", "reason": "which database?"})}}, "Kai")
	goalID := f.goal("active")
	jobID := f.job(goalID, "implement", "Kai", "edit")
	f.start(goalID)
	eventually(t, func() bool { return f.state("jobs", jobID) == "blocked" && f.state("goals", goalID) == "blocked" })
	if got := f.data("goals", goalID)["reason"]; got != "which database?" {
		t.Fatalf("goal reason %v", got)
	}

	script := encode(map[string]any{"Kai": [][]object{{{"write": object{"path": "db.txt", "content": "pg"}}, report(object{"status": "done"})[0]}}})
	if err := os.WriteFile(os.Getenv("LEGOS_FAKE_SCRIPT"), []byte(script), 0o600); err != nil {
		t.Fatal(err)
	}
	retried := f.call("POST", "/jobs/"+jobID+"/retry", object{"answer": "postgres"}, 200)
	if retried["attempt"] != float64(1) || !strings.Contains(stringValue(retried["brief"]), "postgres") {
		t.Fatalf("retry result %v", retried)
	}
	eventually(t, func() bool { return f.state("jobs", jobID) == "done" && f.state("goals", goalID) == "checking" })
	f.call("GET", "/jobs/"+jobID, nil, 200)
}

func TestEndTurnWithoutJobReportFailsOnMCPEngine(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{{{"text": "all done"}}}}, "Kai")
	goalID := f.goal("active")
	jobID := f.job(goalID, "implement", "Kai", "edit")
	f.start(goalID)
	eventually(t, func() bool { return f.state("jobs", jobID) == "failed" && f.state("goals", goalID) == "blocked" })
	if got := f.data("jobs", jobID)["reason"]; got != "no job_report" {
		t.Fatalf("reason %v", got)
	}
}

func TestCancelStopsRunningJobAndLoop(t *testing.T) {
	defer func(old time.Duration) { killGrace = old }(killGrace)
	killGrace = 200 * time.Millisecond
	f := newJobFixture(t, map[string]any{"Kai": [][]object{{{"sleep_ms": 5000}, report(object{"status": "done"})[0]}}}, "Kai")
	goalID := f.goal("active")
	jobID := f.job(goalID, "implement", "Kai", "edit")
	queued := f.job(goalID, "later", "Kai", "edit", "implement")
	f.start(goalID)
	eventually(t, func() bool { return f.state("jobs", jobID) == "running" })
	if _, err := f.d.moveGoal(goalID, goal.Active, goal.Cancelled, nil); err != nil {
		t.Fatal(err)
	}
	if err := f.d.exec.Cancel(f.d.ctx, goalID); err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool { return f.state("jobs", jobID) == "cancelled" })
	if f.state("jobs", queued) != "cancelled" {
		t.Fatalf("pending job is %s", f.state("jobs", queued))
	}
	x := f.d.exec.(*executor)
	eventually(t, func() bool {
		x.mu.Lock()
		defer x.mu.Unlock()
		return len(x.runs) == 0 && len(x.live) == 0
	})
}

func TestReviewJobEndCallsChecker(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Iris": [][]object{report(object{"status": "done", "verdict": "approve", "notes": []object{{"file": "a.go", "line": 3, "text": "nit"}}})}}, "Iris")
	goalID := f.goal("checking")
	jobID, err := f.d.exec.AddJob(f.d.ctx, goalID, goal.JobSpec{Key: "review", Agent: "Iris", Kind: "review", Source: "r", Title: "Review", Brief: "look"})
	if err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool { _, ended := f.checker.calls(); return f.state("jobs", jobID) == "done" && len(ended) == 1 })
	if _, ended := f.checker.calls(); ended[0] != jobID {
		t.Fatalf("ended %v", ended)
	}
	job := f.data("jobs", jobID)
	notes, _ := job["review_notes"].([]any)
	if len(notes) != 1 || notes[0].(map[string]any)["state"] != "open" || notes[0].(map[string]any)["id"] == "" || job["report"].(map[string]any)["verdict"] != "approve" {
		t.Fatalf("review data %v", job)
	}
	if f.state("goals", goalID) != "checking" {
		t.Fatal("the executor must not move a checking goal on a review job end")
	}
}

func TestJobReportToolRejectsChatSessions(t *testing.T) {
	d, _ := newAPI(t)
	token := d.mcp.Issue(mcp.Session{SessionID: "ses_x"})
	req, _ := http.NewRequest("POST", d.MCPURL, strings.NewReader(`{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"job_report","arguments":{"status":"done"}}}`))
	req.Header.Set("Authorization", "Bearer "+token)
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	data, _ := io.ReadAll(resp.Body)
	if !strings.Contains(string(data), "forbidden") {
		t.Fatalf("got %s", data)
	}
}

func TestJobUsageCountsTowardGoalTokens(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{{{"usage": object{"inputTokens": 100, "outputTokens": 20, "totalTokens": 130}}, report(object{"status": "done"})[0]}}}, "Kai")
	goalID := f.goal("active")
	jobID := f.job(goalID, "implement", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool { return f.state("jobs", jobID) == "done" })
	usage, _ := f.data("jobs", jobID)["usage"].(map[string]any)
	used, _ := f.data("goals", goalID)["used"].(map[string]any)
	if usage["totalTokens"] != float64(130) || used["tokens"] != float64(130) {
		t.Fatalf("usage %v used %v", usage, used)
	}
}

func TestJobWithoutUsageLeavesTokensUntouched(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	goalID := f.goal("active")
	jobID := f.job(goalID, "implement", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool { return f.state("jobs", jobID) == "done" })
	used, _ := f.data("goals", goalID)["used"].(map[string]any)
	if _, has := f.data("jobs", jobID)["usage"]; has || used["tokens"] != float64(0) {
		t.Fatalf("job %v used %v", f.data("jobs", jobID), used)
	}
}

func TestGoalBlocksWhenTokenLimitReached(t *testing.T) {
	f := newJobFixture(t, map[string]any{"Kai": [][]object{{{"sleep_ms": 5000}, report(object{"status": "done"})[0]}}}, "Kai")
	goalID := f.goal("active")
	f.job(goalID, "implement", "Kai", "read")
	if _, err := f.d.db.Exec("UPDATE goals SET data=json_set(data,'$.limits.tokens',100,'$.used.tokens',100) WHERE id=?", goalID); err != nil {
		t.Fatal(err)
	}
	f.start(goalID)
	eventually(t, func() bool { return f.state("goals", goalID) == "blocked" })
	if f.data("goals", goalID)["reason"] != "limit" {
		t.Fatalf("goal %v", f.data("goals", goalID))
	}
}
