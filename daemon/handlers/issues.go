package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"regexp"
	"slices"
	"strings"
	"sync"
	"time"

	"factory/internal/acp"
	"factory/internal/git"
	"factory/internal/goal"
	"factory/internal/mcp"
	"factory/internal/store"
)

const maxParallel = 2

var killGrace = 10 * time.Second

// executor implements goal.Executor and goal.IssueReporter. One loop goroutine per goal owns scheduling and the
// goal's state; issue workers own their own issue's transitions and wake the loop when they end.
type executor struct {
	d    *Server
	cand sync.Mutex // serialises candidate creation
	mu   sync.Mutex // guards runs, live and issueRun.peer/native
	runs map[string]*goalRun
	live map[string]*issueRun
}

type goalRun struct {
	wake     chan struct{}
	cancel   context.CancelFunc
	timer    *time.Timer
	nextWake time.Time
}

type issueRun struct {
	cancel        context.CancelFunc
	peer          *acp.Peer
	native        string
	commentCursor int64
	engine        *liveEngine
	cancelled     bool
}

func (d *Server) initIssues() {
	x := &executor{d: d, runs: map[string]*goalRun{}, live: map[string]*issueRun{}}
	d.exec, d.reporter = x, x
	x.initDelegation()
	d.mcp.Handle("issue_report", "End your issue: report done or blocked.",
		`{"type":"object","required":["status"],"properties":{"status":{"enum":["done","blocked"]},"summary":{"type":"string"},"reason":{"type":"string"},"verdict":{"enum":["approve","changes"]},"notes":{"type":"array","items":{"type":"object","properties":{"file":{"type":"string"},"line":{"type":"integer"},"text":{"type":"string"}}}}}}`,
		func(ctx context.Context, s mcp.Session, args json.RawMessage) (any, error) {
			if s.IssueID == "" {
				return nil, &mcp.ToolError{Code: "forbidden", Message: "issue_report is only available inside a issue"}
			}
			var r goal.IssueReport
			if err := json.Unmarshal(args, &r); err != nil {
				return nil, &mcp.ToolError{Code: "validation_failed", Message: "invalid arguments"}
			}
			var p problem
			if err := d.reporter.Report(ctx, s.IssueID, r); errors.As(err, &p) {
				return nil, &mcp.ToolError{Code: p.code, Message: p.detail}
			} else if err != nil {
				return nil, err
			}
			return object{"ok": true}, nil
		})
}

// RecoverIssues blocks interrupted goals and resumes goals whose issues can still run.
func (d *Server) RecoverIssues() {
	if err := d.exec.Recover(d.ctx); err != nil {
		d.log.Error("recover issues", "error", err)
	}
}

func (d *Server) registerIssues(handle func(pattern string, auth bool, next endpoint)) {
	x := d.exec.(*executor)
	d.registerIssueComments(handle)
	handle("GET /issues/{issue_id}", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		issue, err := d.db.Get("issues", r.PathValue("issue_id"))
		if err != nil {
			return err
		}
		reply(w, 200, publicIssue(issue))
		return nil
	})
	handle("GET /issues/{issue_id}/runs", true, d.listRecords("runs", "issue_id"))
	handle("GET /spaces/{space_id}/issues", true, d.listSpaceIssues)
	handle("POST /issues/{issue_id}/cancel", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		issue, err := x.cancelIssue(r.PathValue("issue_id"))
		if err == nil {
			reply(w, 200, publicIssue(issue))
		}
		return err
	})
	handle("POST /issues/{issue_id}/retry", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		input := object{}
		if r.ContentLength != 0 {
			var err error
			if input, err = body(w, r); err != nil {
				return err
			}
		}
		issue, err := x.retry(r.PathValue("issue_id"), stringValue(input["answer"]))
		if err == nil {
			reply(w, 200, publicIssue(issue))
		}
		return err
	})
}

func (d *Server) listSpaceIssues(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("space_id")
	if _, err := d.db.Get("spaces", id); err != nil {
		return err
	}
	rows, err := d.db.Query("SELECT data FROM issues WHERE parent IN (SELECT id FROM goals WHERE parent=?) ORDER BY rowid", id)
	if err != nil {
		return err
	}
	defer rows.Close()
	issues := []object{}
	for rows.Next() {
		issue, err := store.ReadObject(rows)
		if err != nil {
			return err
		}
		issues = append(issues, publicIssue(issue))
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": issues})
	return nil
}

func (x *executor) ensure(goalID string) {
	x.mu.Lock()
	defer x.mu.Unlock()
	if r := x.runs[goalID]; r != nil {
		select {
		case r.wake <- struct{}{}:
		default:
		}
		return
	}
	if x.d.ctx.Err() != nil {
		return
	}
	ctx, cancel := context.WithCancel(x.d.ctx)
	r := &goalRun{wake: make(chan struct{}, 1), cancel: cancel}
	r.wake <- struct{}{}
	x.runs[goalID] = r
	x.d.workers.Add(1)
	go x.loop(ctx, goalID, r)
}

func (x *executor) Start(ctx context.Context, goalID string) error {
	if err := x.candidate(ctx, goalID); err != nil {
		// The goal is already active; without this it would wait forever for a loop that never starts.
		if _, moveErr := x.d.moveGoal(goalID, goal.Active, goal.Blocked, func(v object) { v["reason"] = err.Error() }); moveErr != nil {
			x.d.log.Error("block goal", "goal", goalID, "error", moveErr)
		}
		return err
	}
	x.ensure(goalID)
	return nil
}

var slugRe = regexp.MustCompile(`[^a-z0-9]+`)

func (x *executor) candidate(ctx context.Context, goalID string) error {
	x.cand.Lock()
	defer x.cand.Unlock()
	g, err := x.d.db.Get("goals", goalID)
	if err != nil || g["candidate"] != nil {
		return err
	}
	issues, err := x.d.db.List("issues", goalID)
	if err != nil {
		return err
	}
	i := slices.IndexFunc(issues, func(j object) bool { return j["kind"] == "edit" })
	if i < 0 {
		return nil
	}
	if issues[i]["source_id"] == nil {
		return bad("An editing issue needs a repo source")
	}
	source, err := x.d.db.Get("sources", stringValue(issues[i]["source_id"]))
	if err != nil {
		return err
	}
	if source["kind"] != "repo" {
		return bad("An editing issue needs a repo source")
	}
	slug := strings.Trim(slugRe.ReplaceAllString(strings.ToLower(stringValue(g["title"])), "-"), "-")
	branch := "goal/" + goalID + "-" + slug[:min(len(slug), 40)]
	tree, err := x.d.addWorktree(ctx, source, strings.TrimSuffix(branch, "-"), "")
	if err != nil {
		return err
	}
	if err := x.d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("INSERT INTO worktrees(id,parent,data) VALUES(?,?,?)", tree["id"], source["id"], encode(tree)); err != nil {
			return err
		}
		if err := emit(tx, "space:"+stringValue(source["space_id"]), "worktree.updated", tree); err != nil {
			return err
		}
		return patch(tx, "goals", goalID, func(v object) error {
			v["candidate"] = object{"source_id": source["id"], "worktree_id": tree["id"], "sha": nil, "merged_commit": nil}
			return nil
		})
	}); err != nil {
		x.d.rollbackWorktree(stringValue(source["path"]), tree)
		return err
	}
	return nil
}

func patch(tx *sql.Tx, table, id string, mutate func(object) error) error {
	var raw string
	if err := tx.QueryRow("SELECT data FROM "+table+" WHERE id=?", id).Scan(&raw); err != nil {
		return err
	}
	var v object
	if err := json.Unmarshal([]byte(raw), &v); err != nil {
		return err
	}
	if err := mutate(v); err != nil {
		return err
	}
	_, err := tx.Exec("UPDATE "+table+" SET data=? WHERE id=?", encode(v), id)
	return err
}

func (x *executor) AddIssue(ctx context.Context, goalID string, spec goal.IssueSpec) (string, error) {
	d := x.d
	g, err := d.db.Get("goals", goalID)
	if err != nil {
		return "", err
	}
	if !slices.Contains([]string{"edit", "review", "read"}, spec.Kind) {
		return "", bad("kind must be edit, review or read")
	}
	agents, err := d.db.List("agents", "")
	if err != nil {
		return "", err
	}
	i := slices.IndexFunc(agents, func(a object) bool {
		return a["id"] == spec.Agent || strings.EqualFold(stringValue(a["name"]), spec.Agent)
	})
	if i < 0 {
		return "", bad("Unknown agent " + spec.Agent)
	}
	var sourceID any
	if spec.Source != "" {
		sources, err := d.db.List("sources", stringValue(g["space_id"]))
		if err != nil {
			return "", err
		}
		j := slices.IndexFunc(sources, func(s object) bool { return s["id"] == spec.Source || s["name"] == spec.Source })
		if j < 0 {
			return "", problem{422, "outside_space", "Unknown source " + spec.Source}
		}
		sourceID = sources[j]["id"]
	}
	existing, err := d.db.List("issues", goalID)
	if err != nil {
		return "", err
	}
	for _, key := range spec.Needs {
		if !slices.ContainsFunc(existing, func(j object) bool { return j["key"] == key }) {
			return "", bad("Unknown issue key in needs: " + key)
		}
	}
	id := newID("iss")
	if spec.Key == "" {
		spec.Key = id
	}
	needs := spec.Needs
	if needs == nil {
		needs = []string{}
	}
	issue := object{"id": id, "goal_id": goalID, "space_id": g["space_id"], "key": spec.Key, "agent_id": agents[i]["id"], "kind": spec.Kind,
		"title": spec.Title, "brief": spec.Brief, "blocked_by": needs, "source_id": sourceID, "worktree_id": nil, "state": "pending",
		"reason": nil, "attempt": 0, "report": nil, "review_notes": []object{}, "created_at": timestamp()}
	if spec.Wake != "" {
		issue["wake_reason"] = spec.Wake
	}
	if spec.Parent != "" {
		issue["parent_id"] = spec.Parent
	}
	if spec.Escalates != "" {
		issue["escalates"] = spec.Escalates
	}
	if _, err := d.db.Exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,'pending',?)", id, goalID, encode(issue)); err != nil {
		return "", err
	}
	d.recordActivity(stringValue(g["space_id"]), "daemon", "issue.created", "issue", id, object{"goal_id": goalID, "agent_id": issue["agent_id"], "title": spec.Title})
	if spec.Kind == "edit" {
		if err := x.candidate(ctx, goalID); err != nil {
			return "", err
		}
	}
	x.ensure(goalID)
	return id, nil
}

func (x *executor) Report(ctx context.Context, issueID string, r goal.IssueReport) error {
	issue, err := x.d.db.Get("issues", issueID)
	if err != nil {
		return err
	}
	switch {
	case r.Status != "done" && r.Status != "blocked":
		return bad("status must be done or blocked")
	case r.Status == "blocked" && r.Reason == "":
		return bad("reason is required when blocked")
	case r.Verdict != "" && (issue["kind"] != "review" || r.Verdict != "approve" && r.Verdict != "changes"):
		return bad("verdict is only valid for review issues: approve or changes")
	}
	notes := []object{}
	for _, n := range r.Notes {
		notes = append(notes, object{"id": newID("note"), "file": n.File, "line": n.Line, "text": n.Text, "state": "open"})
	}
	return x.d.transaction(func(tx *sql.Tx) error {
		return patch(tx, "issues", issueID, func(v object) error {
			if v["state"] != "running" && v["state"] != "awaiting_permission" {
				return conflict("The issue is not running")
			}
			if v["report"] != nil {
				return conflict("The issue already reported")
			}
			v["report"] = object{"status": r.Status, "summary": r.Summary, "reason": r.Reason, "verdict": r.Verdict}
			if issue["kind"] == "review" {
				v["review_notes"] = notes
			}
			return nil
		})
	})
}

func (x *executor) Cancel(ctx context.Context, goalID string) error {
	x.d.cancelChecks(goalID)
	x.mu.Lock()
	r := x.runs[goalID]
	delete(x.runs, goalID)
	x.mu.Unlock()
	if r != nil {
		r.cancel()
	}
	issues, err := x.d.db.List("issues", goalID)
	for _, j := range issues {
		if _, cerr := x.cancelIssue(stringValue(j["id"])); cerr != nil && !errors.As(cerr, &problem{}) {
			err = cerr
		}
	}
	return err
}

func (x *executor) cancelIssue(id string) (object, error) {
	d := x.d
	issue, err := d.db.Get("issues", id)
	if err != nil {
		return nil, err
	}
	from := goal.IssueState(stringValue(issue["state"]))
	to := goal.IssueCancelling
	if from == goal.IssuePending || from == goal.IssueQueued || from == goal.IssueBlocked || from == goal.IssueFailed {
		to = goal.IssueCancelled
	}
	if issue, err = d.moveIssue(id, from, to, nil, "you"); err != nil {
		return nil, err
	}
	x.mu.Lock()
	jr := x.live[id]
	var peer *acp.Peer
	var native string
	if jr != nil {
		jr.cancelled = true
		peer, native = jr.peer, jr.native
	}
	x.mu.Unlock()
	switch {
	case jr == nil:
		x.d.closeIssueEngine(issue)
	case peer == nil:
		jr.cancel()
	default:
		time.AfterFunc(killGrace, peer.Stop)
		go func() {
			_ = peer.Write(acp.Message{Method: "session/cancel", Params: acp.Raw(object{"sessionId": native})})
		}()
	}
	x.wake(stringValue(issue["goal_id"]))
	return issue, nil
}

func (x *executor) retry(id, answer string) (object, error) {
	d := x.d
	issue, err := d.db.Get("issues", id)
	if err != nil {
		return nil, err
	}
	escalation := stringValue(issue["escalation"])
	if sub := stringValue(issue["escalates"]); sub != "" {
		escalation, id = id, sub
		if issue, err = d.db.Get("issues", id); err != nil {
			return nil, err
		}
	}
	g, err := d.db.Get("goals", stringValue(issue["goal_id"]))
	if err != nil {
		return nil, err
	}
	if g["state"] != "blocked" && g["state"] != "active" {
		return nil, conflict("The goal is " + stringValue(g["state"]))
	}
	issue, err = d.moveIssueWithAnswer(id, goal.IssueState(stringValue(issue["state"])), goal.IssueQueued, func(v object) {
		v["attempt"] = v["attempt"].(float64) + 1
		v["reason"], v["report"], v["wake_reason"], v["escalation"] = nil, nil, "answered", nil
		if answer != "" {
			v["brief"] = stringValue(v["brief"]) + "\n\nAnswer: " + answer
		}
	}, answer, "you")
	if err != nil {
		return nil, err
	}
	if e, err := d.db.Get("issues", escalation); err == nil {
		_, _ = d.moveIssue(escalation, goal.IssueState(stringValue(e["state"])), goal.IssueCancelled, nil, "you")
	}
	if g["state"] == "blocked" {
		if _, err := d.moveGoal(stringValue(g["id"]), goal.Blocked, goal.Active, func(v object) { delete(v, "reason") }, "you"); err != nil {
			return nil, err
		}
	}
	x.ensure(stringValue(g["id"]))
	return issue, nil
}

func (x *executor) Recover(ctx context.Context) error {
	d := x.d
	rows, err := d.db.Query("SELECT id,state,parent FROM issues WHERE state IN ('starting','running','awaiting_permission','cancelling')")
	if err != nil {
		return err
	}
	type stale struct{ id, state, goal string }
	var found []stale
	for rows.Next() {
		var s stale
		if err := rows.Scan(&s.id, &s.state, &s.goal); err != nil {
			rows.Close()
			return err
		}
		found = append(found, s)
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	interrupted := func(v object) { v["reason"] = "interrupted" }
	for _, s := range found {
		from := goal.IssueState(s.state)
		if from == goal.IssueCancelling {
			_, err = d.moveIssue(s.id, from, goal.IssueCancelled, nil)
		} else {
			if from == goal.IssueAwaitingPermission {
				_, err = d.moveIssue(s.id, from, goal.IssueRunning, nil)
				from = goal.IssueRunning
			}
			if err == nil {
				_, err = d.moveIssue(s.id, from, goal.IssueFailed, interrupted)
			}
			if err == nil {
				if _, gerr := d.moveGoal(s.goal, goal.Active, goal.Blocked, interrupted); gerr != nil && !errors.As(gerr, &problem{}) {
					err = gerr
				}
			}
		}
		if err != nil {
			return err
		}
	}
	if err := d.recoverChecking(); err != nil {
		return err
	}
	active, err := d.db.Query("SELECT id FROM goals WHERE state IN ('active','checking')")
	if err != nil {
		return err
	}
	defer active.Close()
	var ids []string
	for active.Next() {
		var id string
		if err := active.Scan(&id); err != nil {
			return err
		}
		ids = append(ids, id)
	}
	if err := active.Err(); err != nil {
		return err
	}
	for _, id := range ids {
		if err := x.Start(ctx, id); err != nil {
			current, readErr := d.db.Get("goals", id)
			if readErr != nil {
				return readErr
			}
			state := goal.GoalState(stringValue(current["state"]))
			if _, moveErr := d.moveGoal(id, state, goal.Blocked, func(v object) { v["reason"] = err.Error() }); moveErr != nil {
				return moveErr
			}
		}
	}
	return nil
}

func (x *executor) wake(goalID string) {
	x.mu.Lock()
	defer x.mu.Unlock()
	if r := x.runs[goalID]; r != nil {
		select {
		case r.wake <- struct{}{}:
		default:
		}
	}
}

func (x *executor) loop(ctx context.Context, id string, r *goalRun) {
	defer x.d.workers.Done()
	defer func() {
		x.mu.Lock()
		defer x.mu.Unlock()
		if r.timer != nil {
			r.timer.Stop()
		}
	}()
	tick := time.NewTicker(10 * time.Second)
	defer tick.Stop()
	for {
		select {
		case <-ctx.Done():
			x.mu.Lock()
			if x.runs[id] == r {
				delete(x.runs, id)
			}
			x.mu.Unlock()
			return
		case <-r.wake:
		case <-tick.C:
		}
		if x.step(ctx, id) {
			continue
		}
		x.mu.Lock()
		select {
		case <-r.wake:
			x.mu.Unlock()
			continue
		default:
		}
		if x.runs[id] == r {
			delete(x.runs, id)
		}
		x.mu.Unlock()
		return
	}
}

var busyStates = []string{"pending", "queued", "starting", "running", "awaiting_permission", "cancelling"}

// step reports whether the loop must keep running.
func (x *executor) step(ctx context.Context, id string) bool {
	d := x.d
	g, err := d.db.Get("goals", id)
	if err != nil {
		d.log.Error("goal loop", "goal", id, "error", err)
		return false
	}
	state := goal.GoalState(stringValue(g["state"]))
	if state != goal.Active && state != goal.Checking {
		return false
	}
	block := func(reason any) bool {
		if _, err := d.moveGoal(id, state, goal.Blocked, func(v object) { v["reason"] = reason }); err != nil {
			d.log.Error("block goal", "goal", id, "error", err)
		}
		return false
	}
	if limitReached(g) {
		x.cancelRunning(id)
		return block("limit")
	}
	var issues []object
	for {
		if issues, err = d.db.List("issues", id); err != nil {
			d.log.Error("goal loop", "goal", id, "error", err)
			return false
		}
		if !x.schedule(g, issues) {
			break
		}
	}
	busy, titles := false, []string{}
	var failed object
	for _, j := range issues {
		s := stringValue(j["state"])
		if s == "pending" {
			if title := cancelledDependency(j, issues); title != "" {
				if failed == nil {
					failed = object{"reason": "sub-issue \"" + title + "\" was cancelled"}
				}
				continue
			}
		}
		switch {
		case slices.Contains(busyStates, s):
			busy = true
		case s == "failed" || s == "blocked":
			if x.escalate(g, j, issues) {
				busy = true
			} else if failed == nil {
				failed = j
			}
		case s == "done":
			titles = append(titles, stringValue(j["title"]))
		}
	}
	if state == goal.Checking {
		return busy
	}
	if failed != nil {
		return block(failed["reason"])
	}
	if busy {
		return true
	}
	sha := ""
	if c, _ := g["candidate"].(map[string]any); c != nil {
		tree, err := d.db.Get("worktrees", stringValue(c["worktree_id"]))
		if err == nil {
			_, err = git.Run(ctx, stringValue(tree["path"]), "add", "-A")
		}
		if err == nil {
			_, err = git.Run(ctx, stringValue(tree["path"]), "-c", "user.name=Legos", "-c", "user.email=legos@localhost", "-c", "commit.gpgsign=false",
				"commit", "--allow-empty", "-m", "legos: "+strings.Join(titles, ", "))
		}
		if err == nil {
			sha, err = git.Run(ctx, stringValue(tree["path"]), "rev-parse", "HEAD")
		}
		if err != nil {
			d.log.Error("commit candidate", "goal", id, "error", err)
			return block("commit failed")
		}
	}
	if _, err := d.moveGoal(id, goal.Active, goal.Checking, func(v object) {
		if c, _ := v["candidate"].(map[string]any); c != nil {
			c["sha"] = sha
		}
	}); err != nil {
		d.log.Error("start checking", "goal", id, "error", err)
		return false
	}
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		d.checker.RunAll(d.ctx, id)
	}()
	return false
}

// cancelRunning cancels every in-flight issue of a goal that was blocked by a limit.
func (x *executor) cancelRunning(goalID string) {
	issues, _ := x.d.db.List("issues", goalID)
	for _, j := range issues {
		if slices.Contains([]string{"starting", "running", "awaiting_permission"}, stringValue(j["state"])) {
			_, _ = x.cancelIssue(stringValue(j["id"]))
		}
	}
}

// schedule makes one pass over issues and reports whether it changed any state.
func (x *executor) schedule(g object, issues []object) bool {
	d := x.d
	done, running, lease, changed := map[string]bool{}, 0, false, false
	for _, j := range issues {
		switch s := stringValue(j["state"]); s {
		case "done":
			done[stringValue(j["key"])] = true
		case "starting", "running", "awaiting_permission", "cancelling":
			running++
			lease = lease || j["kind"] == "edit"
		}
	}
	for _, j := range issues {
		needs, _ := parseList(j["blocked_by"])
		if j["state"] == "pending" && !slices.ContainsFunc(needs, func(k string) bool { return !done[k] }) {
			if _, err := d.moveIssue(stringValue(j["id"]), goal.IssuePending, goal.IssueQueued, func(v object) {
				if v["wake_reason"] == nil {
					v["wake_reason"] = "assigned"
					if len(needs) > 0 {
						v["wake_reason"] = "unblocked"
					}
				}
			}); err == nil {
				changed = true
			}
		}
	}
	if changed {
		return true
	}
	c, _ := g["candidate"].(map[string]any)
	for _, j := range issues {
		edit := j["kind"] == "edit"
		if j["state"] != "queued" || running >= maxParallel || edit && lease || x.hasIssueWorker(stringValue(j["id"])) {
			continue
		}
		if ready := issueNumber(j, "wake_ready_ms"); ready > time.Now().UnixMilli() {
			x.wakeAt(stringValue(g["id"]), time.UnixMilli(ready))
			continue
		}
		started, err := d.moveIssue(stringValue(j["id"]), goal.IssueQueued, goal.IssueStarting, func(v object) {
			if edit && c != nil {
				v["worktree_id"] = c["worktree_id"]
			}
		})
		if err != nil {
			var refused admissionRefused
			if errors.As(err, &refused) {
				if _, moveErr := d.moveIssue(stringValue(j["id"]), goal.IssueQueued, goal.IssueBlocked, func(v object) { v["reason"] = refused.Error() }); moveErr == nil {
					x.d.closeIssueEngine(j)
					changed = true
					var budget budgetRefused
					if errors.As(err, &budget) {
						if _, seen := d.budgetCards.LoadOrStore(budget.key, true); !seen {
							d.postCard(stringValue(g["id"]), "budget", budget.scopeID)
						}
					}
				}
			}
			continue
		}
		running, lease, changed = running+1, lease || edit, true
		d.workers.Add(1)
		go x.run(g, started)
	}
	return changed
}

func (x *executor) wakeAt(id string, at time.Time) {
	x.mu.Lock()
	defer x.mu.Unlock()
	r := x.runs[id]
	if r == nil || r.timer != nil && !at.Before(r.nextWake) {
		return
	}
	if r.timer != nil {
		r.timer.Stop()
	}
	r.nextWake = at
	r.timer = time.AfterFunc(time.Until(at), func() {
		x.mu.Lock()
		defer x.mu.Unlock()
		if x.runs[id] != r || !r.nextWake.Equal(at) {
			return
		}
		r.timer = nil
		select {
		case r.wake <- struct{}{}:
		default:
		}
	})
}

func (x *executor) wakeAgentQueues() {
	x.mu.Lock()
	defer x.mu.Unlock()
	for _, r := range x.runs {
		select {
		case r.wake <- struct{}{}:
		default:
		}
	}
}

func (x *executor) hasIssueWorker(id string) bool {
	x.mu.Lock()
	defer x.mu.Unlock()
	return x.live[id] != nil
}

func cancelledDependency(issue object, all []object) string {
	needs, _ := parseList(issue["blocked_by"])
	for _, j := range all {
		if j["state"] == "cancelled" && j["parent_id"] == issue["id"] && slices.Contains(needs, stringValue(j["key"])) {
			return stringValue(j["title"])
		}
	}
	return ""
}
