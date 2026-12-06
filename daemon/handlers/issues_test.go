package handlers

import (
	"bytes"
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

func (c *fakeChecker) IssueEnded(_ context.Context, _, issueID string) {
	c.mu.Lock()
	c.ended = append(c.ended, issueID)
	c.mu.Unlock()
}

func (c *fakeChecker) calls() (int, []string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	return len(c.runAll), slices.Clone(c.ended)
}

type issueFixture struct {
	t       *testing.T
	d       *Server
	call    func(method, path string, input any, want int) object
	checker *fakeChecker
	space   string
	session string
	source  string
	agents  map[string]string
}

func newIssueFixture(t *testing.T, script any, names ...string) *issueFixture {
	t.Helper()
	fakeScript(t, script)
	git, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	d, call := newAPI(t)
	f := &issueFixture{t: t, d: d, call: call, agents: map[string]string{}, checker: &fakeChecker{d: d}}
	d.checker = f.checker
	f.space = stringValue(call("POST", "/spaces", object{"name": "s"}, 201)["id"])
	for _, name := range names {
		f.agents[name] = stringValue(call("POST", "/agents", object{"name": name, "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)["id"])
	}
	f.source = stringValue(call("POST", "/spaces/"+f.space+"/sources", object{"kind": "repo", "name": "r", "path": fixtureRepo(t, git), "base_branch": "main"}, 201)["id"])
	f.session = stringValue(call("POST", "/spaces/"+f.space+"/sessions", object{"mode": "none", "lead_agent_id": f.agents[names[0]]}, 201)["id"])
	return f
}

func (f *issueFixture) goal(state string) string {
	f.t.Helper()
	id := newID("gol")
	value := object{"id": id, "space_id": f.space, "session_id": f.session, "title": "Add healthz", "state": state,
		"limits": object{"minutes": 30}, "used": object{"minutes": 0, "tokens": 0}, "started_at": timestamp(), "candidate": nil}
	f.insert("goals", id, f.space, state, value)
	check := object{"id": newID("chk"), "goal_id": id, "kind": "command", "state": "pending", "spec": object{"cmd": "go test ./..."}}
	f.insert("checks", stringValue(check["id"]), id, "pending", check)
	return id
}

func (f *issueFixture) issue(goalID, key, agent, kind string, needs ...string) string {
	f.t.Helper()
	id := newID("iss")
	if needs == nil {
		needs = []string{}
	}
	value := object{"id": id, "goal_id": goalID, "space_id": f.space, "key": key, "agent_id": f.agents[agent], "kind": kind, "title": key, "brief": "do " + key,
		"blocked_by": needs, "source_id": f.source, "worktree_id": nil, "state": "pending", "reason": nil, "attempt": 0, "report": nil, "review_notes": []object{}}
	f.insert("issues", id, goalID, "pending", value)
	return id
}

func (f *issueFixture) insert(table, id, parent, state string, value object) {
	f.t.Helper()
	if _, err := f.d.db.Exec("INSERT INTO "+table+"(id,parent,state,data) VALUES(?,?,?,?)", id, parent, state, encode(value)); err != nil {
		f.t.Fatal(err)
	}
}

func (f *issueFixture) state(table, id string) string {
	var s string
	_ = f.d.db.QueryRow("SELECT state FROM "+table+" WHERE id=?", id).Scan(&s)
	return s
}

func (f *issueFixture) start(goalID string) {
	f.t.Helper()
	if err := f.d.exec.Start(f.d.ctx, goalID); err != nil {
		f.t.Fatal(err)
	}
}

func (f *issueFixture) data(table, id string) object {
	v, err := f.d.db.Get(table, id)
	if err != nil {
		f.t.Fatal(err)
	}
	return v
}

func report(args object) []object { return []object{{"mcp": "issue_report", "args": args}} }

func TestIssueRunsCommitsCandidateAndStartsChecks(t *testing.T) {
	prompts := filepath.Join(t.TempDir(), "prompts.log")
	t.Setenv("LEGOS_FAKE_PROMPT_LOG", prompts)
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{{
		{"write": object{"path": "a.txt", "content": "hi"}}, {"permission": object{"kind": "execute", "title": "go test"}}, report(object{"status": "done", "summary": "ok"})[0]}}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "edit")
	f.start(goalID)

	var permission object
	eventually(t, func() bool {
		items, _ := f.call("GET", "/permissions", nil, 200)["items"].([]any)
		if len(items) != 1 {
			return false
		}
		permission, _ = items[0].(map[string]any)
		return f.state("issues", issueID) == "awaiting_permission"
	})
	if permission["issue_id"] != issueID {
		t.Fatalf("permission issue_id = %v", permission["issue_id"])
	}
	f.call("POST", "/permissions/"+stringValue(permission["id"])+"/answer", object{"option_id": "yes"}, 200)
	var needs int
	if err := f.d.db.QueryRow(`SELECT COUNT(*) FROM events WHERE topic='needs' AND type IN ('permission.requested','permission.resolved')
		AND coalesce(json_extract(data,'$.id'),json_extract(data,'$.permission_id'))=?`, permission["id"]).Scan(&needs); err != nil || needs != 2 {
		t.Fatalf("needs topic has %d permission events: %v", needs, err)
	}
	eventually(t, func() bool { return f.state("goals", goalID) == "checking" && f.state("issues", issueID) == "done" })
	if data, _ := os.ReadFile(prompts); !bytes.Contains(data, []byte("call issue_report")) {
		t.Fatalf("issue prompt does not ask for issue_report: %s", data)
	}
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
	if f.data("issues", issueID)["worktree_id"] != tree["id"] {
		t.Fatal("edit issue must point at the candidate worktree")
	}
}

func TestIssuesRespectNeedsAndCandidateLease(t *testing.T) {
	step := func(file string) []object {
		return []object{{"write": object{"path": file, "content": file}}, {"sleep_ms": 150}, report(object{"status": "done"})[0]}
	}
	read := append([]object{{"absent": "a.txt"}}, step("c.txt")...)
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{step("a.txt")}, "Mia": [][]object{step("b.txt")}, "Iris": [][]object{read}}, "Kai", "Mia", "Iris")
	goalID := f.goal("active")
	a := f.issue(goalID, "a", "Kai", "edit")
	b := f.issue(goalID, "b", "Mia", "edit")
	c := f.issue(goalID, "c", "Iris", "read", "a")
	f.start(goalID)
	eventually(t, func() bool {
		state := f.state("goals", goalID)
		return state == "checking" || state == "blocked"
	})
	if state := f.state("goals", goalID); state != "checking" {
		t.Fatalf("goal %s: read issue %v", state, f.data("issues", c))
	}
	rows, err := f.d.db.Query("SELECT data FROM events WHERE type='run.state_changed' AND topic=? ORDER BY seq", "goal:"+goalID)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	editing, doneA := map[string]bool{}, false
	for rows.Next() {
		var raw string
		_ = rows.Scan(&raw)
		var e struct {
			IssueID string `json:"issue_id"`
			To      string `json:"to"`
		}
		_ = json.Unmarshal([]byte(raw), &e)
		switch {
		case e.To == "starting" && e.IssueID == c && !doneA:
			t.Fatal("c started before a was done")
		case e.To == "ended" && e.IssueID == a:
			doneA = true
		}
		if e.IssueID == a || e.IssueID == b {
			switch e.To {
			case "starting":
				editing[e.IssueID] = true
			case "ended":
				delete(editing, e.IssueID)
			}
			if len(editing) > 1 {
				t.Fatal("two edit issues held the candidate at once")
			}
		}
	}
	for _, id := range []string{a, b, c} {
		if f.state("issues", id) != "done" {
			t.Fatalf("issue %s is %s", id, f.state("issues", id))
		}
	}
	if err := rows.Close(); err != nil {
		t.Fatal(err)
	}
	worktree := f.data("worktrees", stringValue(sub(f.data("goals", goalID), "candidate")["worktree_id"]))
	repo := f.data("sources", f.source)
	for _, dir := range []string{stringValue(repo["path"]), stringValue(worktree["path"])} {
		if _, err := os.Stat(filepath.Join(dir, "c.txt")); !os.IsNotExist(err) {
			t.Fatalf("read issue left a file in %s: %v", dir, err)
		}
	}
}

func TestRecoverResumesQueuedIssues(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	goalID := f.goal("active")
	issues := []string{f.issue(goalID, "first", "Kai", "edit"), f.issue(goalID, "second", "Kai", "edit")}
	for _, issueID := range issues {
		if _, err := f.d.moveIssue(issueID, goal.IssuePending, goal.IssueQueued, nil); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := f.d.db.Exec("DELETE FROM runs WHERE parent=?", issues[0]); err != nil {
		t.Fatal(err)
	}
	if _, err := f.d.db.Exec("UPDATE issues SET data=json_remove(data,'$.run_id') WHERE id=?", issues[0]); err != nil {
		t.Fatal(err)
	}
	if err := f.d.exec.(*executor).candidate(t.Context(), goalID); err != nil {
		t.Fatal(err)
	}
	if err := f.d.exec.Recover(t.Context()); err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool { return f.state("goals", goalID) == "checking" })
	for _, issueID := range issues {
		if state := f.state("issues", issueID); state != "done" {
			t.Fatalf("recovered issue %s is %s", issueID, state)
		}
		runs := f.call("GET", "/issues/"+issueID+"/runs", nil, 200)["items"].([]any)
		if len(runs) != 1 || runs[0].(map[string]any)["state"] != "ended" {
			t.Fatalf("recovered runs = %v", runs)
		}
	}
}

func TestIssueBlockedThenRetryWithAnswer(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{
		report(object{"status": "blocked", "reason": "which database?"}),
		{{"write": object{"path": "db.txt", "content": "pg"}}, report(object{"status": "done"})[0]},
	}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "edit")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "blocked" && f.state("goals", goalID) == "blocked" })
	if got := f.data("goals", goalID)["reason"]; got != "which database?" {
		t.Fatalf("goal reason %v", got)
	}

	retried := f.call("POST", "/issues/"+issueID+"/retry", object{"answer": "postgres"}, 200)
	if retried["attempt"] != float64(1) || !strings.Contains(stringValue(retried["brief"]), "postgres") {
		t.Fatalf("retry result %v", retried)
	}
	eventually(t, func() bool { return f.state("issues", issueID) == "done" && f.state("goals", goalID) == "checking" })
	f.call("GET", "/issues/"+issueID, nil, 200)
}

func TestIssueRetryWithoutAnswerClosesPendingQuestion(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{
		report(object{"status": "blocked", "reason": "which database?"}),
		report(object{"status": "done"}),
	}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "edit")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "blocked" })
	if _, err := f.d.askUser(t.Context(), mcp.Session{SessionID: f.session, SpaceID: f.space, AgentID: f.agents["Kai"], IssueID: issueID}, json.RawMessage(`{"question":"Which database?"}`)); err != nil {
		t.Fatal(err)
	}
	f.call("POST", "/issues/"+issueID+"/retry", nil, 200)
	var state string
	if err := f.d.db.QueryRow("SELECT state FROM questions WHERE issue_id=?", issueID).Scan(&state); err != nil || state != "closed" {
		t.Fatalf("question state %q, error %v", state, err)
	}
	eventually(t, func() bool { return f.state("issues", issueID) == "done" })
}

func TestEndTurnWithoutIssueReportFailsOnMCPEngine(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{{{"text": "all done"}}}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "edit")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "failed" && f.state("goals", goalID) == "blocked" })
	if got := f.data("issues", issueID)["reason"]; got != "no issue_report" {
		t.Fatalf("reason %v", got)
	}
}

func TestCancelStopsRunningIssueAndLoop(t *testing.T) {
	defer func(old time.Duration) { killGrace = old }(killGrace)
	killGrace = 200 * time.Millisecond
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{{{"sleep_ms": 5000}, report(object{"status": "done"})[0]}}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "edit")
	queued := f.issue(goalID, "later", "Kai", "edit", "implement")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "running" })
	if _, err := f.d.moveGoal(goalID, goal.Active, goal.Cancelled, nil); err != nil {
		t.Fatal(err)
	}
	if err := f.d.exec.Cancel(f.d.ctx, goalID); err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool { return f.state("issues", issueID) == "cancelled" })
	if f.state("issues", queued) != "cancelled" {
		t.Fatalf("pending issue is %s", f.state("issues", queued))
	}
	x := f.d.exec.(*executor)
	eventually(t, func() bool {
		x.mu.Lock()
		defer x.mu.Unlock()
		return len(x.runs) == 0 && len(x.live) == 0
	})
}

func TestReviewIssueEndCallsChecker(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Iris": [][]object{report(object{"status": "done", "verdict": "approve", "notes": []object{{"file": "a.go", "line": 3, "text": "nit"}}})}}, "Iris")
	goalID := f.goal("checking")
	issueID, err := f.d.exec.AddIssue(f.d.ctx, goalID, goal.IssueSpec{Key: "review", Agent: "Iris", Kind: "review", Source: "r", Title: "Review", Brief: "look"})
	if err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool {
		_, ended := f.checker.calls()
		return f.state("issues", issueID) == "done" && len(ended) == 1
	})
	if _, ended := f.checker.calls(); ended[0] != issueID {
		t.Fatalf("ended %v", ended)
	}
	issue := f.data("issues", issueID)
	notes, _ := issue["review_notes"].([]any)
	if len(notes) != 1 || notes[0].(map[string]any)["state"] != "open" || notes[0].(map[string]any)["id"] == "" || issue["report"].(map[string]any)["verdict"] != "approve" {
		t.Fatalf("review data %v", issue)
	}
	if f.state("goals", goalID) != "checking" {
		t.Fatal("the executor must not move a checking goal on a review issue end")
	}
}

func TestIssueReportToolRejectsChatSessions(t *testing.T) {
	d, _ := newAPI(t)
	token := d.mcp.Issue(mcp.Session{SessionID: "ses_x"})
	req, _ := http.NewRequest("POST", d.MCPURL, strings.NewReader(`{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"issue_report","arguments":{"status":"done"}}}`))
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

func TestIssueUsageCountsTowardGoalTokens(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{{{"usage": object{"inputTokens": 100, "outputTokens": 20, "totalTokens": 130}}, report(object{"status": "done"})[0]}}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" })
	usage, _ := f.data("issues", issueID)["usage"].(map[string]any)
	used, _ := f.data("goals", goalID)["used"].(map[string]any)
	if usage["totalTokens"] != float64(130) || used["tokens"] != float64(130) {
		t.Fatalf("usage %v used %v", usage, used)
	}
}

func TestIssueWithoutUsageLeavesTokensUntouched(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done"})}}, "Kai")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "read")
	f.start(goalID)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" })
	used, _ := f.data("goals", goalID)["used"].(map[string]any)
	if _, has := f.data("issues", issueID)["usage"]; has || used["tokens"] != float64(0) {
		t.Fatalf("issue %v used %v", f.data("issues", issueID), used)
	}
}

func TestGoalBlocksWhenTokenLimitReached(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{{{"sleep_ms": 5000}, report(object{"status": "done"})[0]}}}, "Kai")
	goalID := f.goal("active")
	f.issue(goalID, "implement", "Kai", "read")
	if _, err := f.d.db.Exec("UPDATE goals SET data=json_set(data,'$.limits.tokens',100,'$.used.tokens',100) WHERE id=?", goalID); err != nil {
		t.Fatal(err)
	}
	f.start(goalID)
	eventually(t, func() bool { return f.state("goals", goalID) == "blocked" })
	if f.data("goals", goalID)["reason"] != "limit" {
		t.Fatalf("goal %v", f.data("goals", goalID))
	}
}

func TestGoalTokensDiscountCacheReads(t *testing.T) {
	usage := map[string]any{"totalTokens": 169669.0, "cachedReadTokens": 137515.0, "cachedWriteTokens": 31448.0}
	if got := goalTokens(usage); got != 169669-137515+13751 {
		t.Fatalf("goalTokens = %d", got)
	}
	if got := goalTokens(map[string]any{"inputTokens": 10.0, "outputTokens": 5.0}); got != 15 {
		t.Fatalf("without cache fields goalTokens = %d", got)
	}
	if got := goalTokens(map[string]any{"inputTokens": 100.0, "outputTokens": 200.0, "cachedReadTokens": 10000.0}); got != 1300 {
		t.Fatalf("without total goalTokens = %d", got)
	}
}
