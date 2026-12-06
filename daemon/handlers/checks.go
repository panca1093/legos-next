package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"sync"
	"time"

	"factory/internal/git"
	"factory/internal/goal"
)

type checker struct{ d *Server }

func (c checker) RunAll(ctx context.Context, goalID string) { c.d.runChecks(ctx, goalID, "") }
func (c checker) IssueEnded(ctx context.Context, goalID, issueID string) {
	c.d.reviewEnded(ctx, goalID, issueID)
}

// Serializes merges so two requests never squash into the base checkout at once.
var mergeMu sync.Mutex

// goalLocks make merge, accept, reopen and note fixes mutually exclusive per goal; one mutex per goal id is kept for the daemon's lifetime.
var goalLocks sync.Map

func lockGoal(id string) func() {
	m, _ := goalLocks.LoadOrStore(id, &sync.Mutex{})
	m.(*sync.Mutex).Lock()
	return m.(*sync.Mutex).Unlock
}

func (d *Server) initChecks() {
	d.checker = checker{d}
	d.registerCardAnswerer(d.checkAnswer)
}

func (d *Server) registerChecks(handle func(pattern string, auth bool, next endpoint)) {
	handle("POST /goals/{goal_id}/review-notes/{note_id}/resolve", true, d.resolveNote)
	handle("POST /goals/{goal_id}/merge", true, d.merge)
	handle("POST /goals/{goal_id}/accept", true, d.accept)
	handle("POST /goals/{goal_id}/reopen", true, d.reopen)
	handle("POST /goals/{goal_id}/limits", true, d.extendLimits)
	handle("POST /checks/{check_id}/rerun", true, d.rerun)
}

func (d *Server) patch(table, id string, mutate func(object), event string) (object, error) {
	var v object
	err := d.transaction(func(tx *sql.Tx) error {
		var raw string
		if err := tx.QueryRow("SELECT data FROM "+table+" WHERE id=?", id).Scan(&raw); err != nil {
			return err
		}
		if err := json.Unmarshal([]byte(raw), &v); err != nil {
			return err
		}
		mutate(v)
		if _, err := tx.Exec("UPDATE "+table+" SET state=?,data=? WHERE id=?", v["state"], encode(v), id); err != nil {
			return err
		}
		if event == "" {
			return nil
		}
		return emit(tx, "goal:"+stringValue(v["goal_id"]), event, v)
	})
	return v, err
}

func (d *Server) setCheck(id string, mutate func(object)) {
	v, err := d.patch("checks", id, mutate, "check.updated")
	if err != nil {
		d.log.Error("update check", "check", id, "error", err)
		return
	}
	d.recordActivity("goal:"+stringValue(v["goal_id"]), "daemon", "check.updated", "check", id, object{"state": v["state"], "goal_id": v["goal_id"]})
}

func (d *Server) postCard(goalID, card, ref string) {
	g, err := d.db.Get("goals", goalID)
	if err != nil {
		return
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		return addMessage(tx, newMessage(stringValue(g["session_id"]), object{"kind": "system"}, object{"type": "card", "card": card, "ref": ref}))
	}); err != nil {
		d.log.Error("post card", "card", card, "error", err)
	}
}

type checkRun struct{ cancel context.CancelFunc }

// checkRuns holds each goal's in-flight check run so cancelling the goal can stop it.
var checkRuns sync.Map

// cancelChecks stops a goal's running checks and records every unfinished check as cancelled.
func (d *Server) cancelChecks(goalID string) {
	if r, ok := checkRuns.Load(goalID); ok {
		r.(*checkRun).cancel()
	}
	checks, _ := d.db.List("checks", goalID)
	for _, c := range checks {
		if c["state"] == "pending" || c["state"] == "running" {
			d.setCheck(stringValue(c["id"]), func(v object) { v["state"] = "cancelled" })
		}
	}
}

// recoverChecking fails the in-flight checks of goals whose checker died with the daemon and blocks those goals.
func (d *Server) recoverChecking() error {
	rows, err := d.db.Query("SELECT id FROM goals WHERE state='checking'")
	if err != nil {
		return err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return err
		}
		ids = append(ids, id)
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	for _, id := range ids {
		checks, err := d.db.List("checks", id)
		if err != nil {
			return err
		}
		if d.hasQueuedReviews(checks) {
			continue
		}
		for _, c := range checks {
			if c["state"] == "running" {
				d.setCheck(stringValue(c["id"]), func(v object) { v["state"], v["evidence"] = "failed", "interrupted by a daemon restart" })
			}
		}
		if _, err := d.moveGoal(id, goal.Checking, goal.Blocked, func(v object) { v["reason"] = "interrupted" }); err != nil && !errors.As(err, &problem{}) {
			return err
		}
	}
	return nil
}

func (d *Server) hasQueuedReviews(checks []object) bool {
	queued := false
	for _, check := range checks {
		if check["state"] == "passed" {
			continue
		}
		if check["kind"] != "review" || check["state"] != "running" {
			return false
		}
		issue, err := d.db.Get("issues", stringValue(sub(check, "spec")["issue_id"]))
		if err != nil || (issue["state"] != "pending" && issue["state"] != "queued") {
			return false
		}
		queued = true
	}
	return queued
}

func (d *Server) runChecks(ctx context.Context, goalID, only string) {
	g, err := d.db.Get("goals", goalID)
	if err != nil || g["state"] != "checking" {
		return
	}
	ctx, cancel := context.WithCancel(ctx)
	run := &checkRun{cancel}
	checkRuns.Store(goalID, run)
	defer checkRuns.CompareAndDelete(goalID, run)
	defer cancel()
	cand := sub(g, "candidate")
	sha := stringValue(cand["sha"])
	var source object
	if cand != nil {
		if source, err = d.db.Get("sources", stringValue(cand["source_id"])); err != nil || sha == "" {
			return
		}
	}
	checks, err := d.db.List("checks", goalID)
	if err != nil {
		return
	}
	for _, c := range checks {
		if only == "" || only == c["id"] {
			d.setCheck(stringValue(c["id"]), func(v object) {
				v["state"], v["candidate_sha"], v["evidence"] = "pending", sha, ""
				delete(sub(v, "spec"), "issue_id")
			})
		}
	}
	for _, c := range checks {
		if (only != "" && only != c["id"]) || c["kind"] == "review" {
			continue
		}
		d.setCheck(stringValue(c["id"]), func(v object) { v["state"] = "running" })
		spec, ok, evidence := sub(c, "spec"), false, ""
		checkStarted := time.Now()
		switch {
		case cand == nil:
			evidence = "a goal without a candidate cannot run " + stringValue(c["kind"]) + " checks"
		case c["kind"] == "http":
			ok, evidence = runHTTP(ctx, spec)
		default:
			ok, evidence = d.runCommand(ctx, stringValue(source["path"]), sha, spec)
		}
		spanStatus := "error"
		if ok {
			spanStatus = "ok"
		}
		d.recordSpan(stringValue(g["session_id"]), goalID, "", "", "check", spanStatus, checkStarted)
		if ctx.Err() != nil {
			d.setCheck(stringValue(c["id"]), func(v object) { v["state"] = "cancelled" })
			return
		}
		d.setCheck(stringValue(c["id"]), func(v object) {
			v["state"], v["evidence"] = map[bool]string{true: "passed", false: "failed"}[ok], evidence
		})
		if !ok {
			break
		}
	}
	d.settle(ctx, goalID)
}

// lastEditor returns the agent name of the goal's most recent done edit issue.
func (d *Server) lastEditor(goalID string) string {
	issues, _ := d.db.List("issues", goalID)
	id := ""
	for _, j := range issues {
		if j["kind"] == "edit" && j["state"] == "done" {
			id = stringValue(j["agent_id"])
		}
	}
	return d.agentName(id)
}

func (d *Server) agentName(id string) string {
	a, err := d.db.Get("agents", id)
	if err != nil {
		return ""
	}
	return stringValue(a["name"])
}

func checkName(c object) string {
	spec := sub(c, "spec")
	for _, v := range []any{c["title"], spec["run"], spec["url"], c["kind"]} {
		if s := stringValue(v); s != "" {
			return s
		}
	}
	return ""
}

func (d *Server) block(goalID, reason string) {
	if _, err := d.moveGoal(goalID, goal.Checking, goal.Blocked, func(v object) { v["reason"] = reason }); err != nil {
		d.log.Error("block goal", "goal", goalID, "error", err)
	}
}

func (d *Server) autoFix(ctx context.Context, g, failed object) {
	id, rounds, agent := stringValue(g["id"]), num(g["fix_rounds"]), d.lastEditor(stringValue(g["id"]))
	if rounds >= 2 {
		d.block(id, "auto-fix rounds used up")
		return
	}
	if agent == "" {
		d.block(id, "no editing agent to fix the failed check")
		return
	}
	if _, err := d.moveGoal(id, goal.Checking, goal.Active, func(v object) { v["fix_rounds"] = rounds + 1 }); err != nil {
		d.log.Error("auto-fix", "goal", id, "error", err)
		return
	}
	brief := "Check failed: " + checkName(failed) + "\n\n" + stringValue(failed["evidence"])
	d.addIssue(ctx, id, goal.IssueSpec{Key: "fix-" + newID("k"), Wake: "check_failed", Agent: agent, Kind: "edit", Source: stringValue(sub(g, "candidate")["source_id"]), Title: "Fix: " + checkName(failed), Brief: brief})
}

func (d *Server) addIssue(ctx context.Context, goalID string, spec goal.IssueSpec) string {
	issueID, err := d.exec.AddIssue(ctx, goalID, spec)
	if err != nil {
		d.log.Error("add issue", "goal", goalID, "error", err)
	}
	return issueID
}

// settle decides what a checking goal does next from the current check rows.
func (d *Server) settle(ctx context.Context, goalID string) {
	g, err := d.db.Get("goals", goalID)
	if err != nil || g["state"] != "checking" {
		return
	}
	sha := stringValue(sub(g, "candidate")["sha"])
	checks, err := d.db.List("checks", goalID)
	if err != nil {
		return
	}
	passed := func(c object) bool { return c["state"] == "passed" && c["candidate_sha"] == sha }
	for _, c := range checks {
		if c["kind"] == "review" {
			continue
		}
		if c["state"] == "failed" && c["candidate_sha"] == sha {
			d.autoFix(ctx, g, c)
			return
		}
		if !passed(c) {
			return
		}
	}
	waiting := false
	for _, c := range checks {
		if c["kind"] != "review" || passed(c) {
			continue
		}
		waiting = true
		if c["state"] != "pending" || c["candidate_sha"] != sha {
			continue
		}
		id := stringValue(c["id"])
		what := "candidate commit " + sha
		if sha == "" {
			what = "the findings"
		}
		brief := "Review " + what + " of the goal \"" + stringValue(g["title"]) + "\". Inspect the work, then call issue_report with verdict approve or changes and your notes."
		issueID := d.addIssue(ctx, goalID, goal.IssueSpec{Key: "review-" + id, Agent: stringValue(sub(c, "spec")["agent"]), Kind: "review", Source: stringValue(sub(g, "candidate")["source_id"]), Title: "Review", Brief: brief})
		d.setCheck(id, func(v object) {
			if issueID == "" {
				v["state"], v["evidence"] = "failed", "could not start the review issue"
				return
			}
			v["state"] = "running"
			sub(v, "spec")["issue_id"] = issueID
		})
	}
	if waiting {
		return
	}
	if _, err := d.moveGoal(goalID, goal.Checking, goal.Met, nil); err != nil {
		d.log.Error("goal met", "goal", goalID, "error", err)
		return
	}
	d.postCard(goalID, "goal_met", goalID)
}

func (d *Server) reviewEnded(ctx context.Context, goalID, issueID string) {
	issue, err := d.db.Get("issues", issueID)
	checks, lerr := d.db.List("checks", goalID)
	if err != nil || lerr != nil {
		return
	}
	report := sub(issue, "report")
	for _, c := range checks {
		if c["kind"] != "review" || sub(c, "spec")["issue_id"] != issueID {
			continue
		}
		ok, evidence := issue["state"] == "done" && report["verdict"] == "approve", stringValue(report["summary"])
		if issue["state"] != "done" {
			evidence = "review issue " + stringValue(issue["state"]) + ": " + stringValue(issue["reason"])
		}
		d.setCheck(stringValue(c["id"]), func(v object) {
			v["state"], v["evidence"] = map[bool]string{true: "passed", false: "failed"}[ok], evidence
		})
	}
	d.postCard(goalID, "review", issueID)
	d.settle(ctx, goalID)
}

func (d *Server) mergeReady(g object, sha string) error {
	cand := sub(g, "candidate")
	if g["state"] != "met" || cand == nil || sha == "" || cand["sha"] != sha {
		return conflict("goal is not met on candidate_sha " + sha)
	}
	checks, err := d.db.List("checks", stringValue(g["id"]))
	if err != nil {
		return err
	}
	for _, c := range checks {
		if c["state"] != "passed" || c["candidate_sha"] != sha {
			return conflict("check " + checkName(c) + " has not passed on " + sha)
		}
	}
	return nil
}

func (d *Server) mergeGoal(ctx context.Context, id, sha, message string) (object, string, error) {
	defer lockGoal(id)()
	mergeMu.Lock()
	defer mergeMu.Unlock()
	g, err := d.db.Get("goals", id)
	if err != nil {
		return nil, "", err
	}
	if err := d.mergeReady(g, sha); err != nil {
		return nil, "", err
	}
	cand := sub(g, "candidate")
	source, err := d.db.Get("sources", stringValue(cand["source_id"]))
	if err != nil {
		return nil, "", err
	}
	repo := stringValue(source["path"])
	if status, err := git.Run(ctx, repo, "status", "--porcelain"); err != nil || status != "" {
		return nil, "", conflict("the base checkout has uncommitted changes")
	}
	if head, err := git.Run(ctx, repo, "symbolic-ref", "--short", "HEAD"); err != nil || head != source["base_branch"] {
		return nil, "", conflict("the base checkout is not on " + stringValue(source["base_branch"]))
	}
	if message == "" {
		message = stringValue(g["title"])
	}
	identity := []string{"-c", "user.name=Legos", "-c", "user.email=legos@localhost", "-c", "commit.gpgsign=false"}
	if _, err := git.Run(ctx, repo, "merge", "--squash", sha); err != nil {
		git.Run(ctx, repo, "reset", "--hard", "HEAD")
		return nil, "", conflict("the candidate does not merge cleanly")
	}
	if _, err := git.Run(ctx, repo, append(identity, "commit", "-m", message)...); err != nil {
		git.Run(ctx, repo, "reset", "--hard", "HEAD")
		return nil, "", conflict("the candidate has no changes to merge")
	}
	commit, err := git.Run(ctx, repo, "rev-parse", "HEAD")
	if err != nil {
		return nil, "", err
	}
	g, err = d.moveGoal(id, goal.Met, goal.Done, func(v object) {
		v["outcome"], v["closed_at"] = "merged", timestamp()
		sub(v, "candidate")["merged_commit"] = commit
	}, "you")
	if err != nil {
		return nil, "", err
	}
	d.removeCandidate(ctx, repo, cand)
	return g, commit, nil
}

func (d *Server) removeCandidate(ctx context.Context, repo string, cand map[string]any) {
	tree, err := d.db.Get("worktrees", stringValue(cand["worktree_id"]))
	if err != nil {
		return
	}
	if _, err := git.Run(ctx, repo, "worktree", "remove", "--force", stringValue(tree["path"])); err != nil {
		d.log.Error("remove candidate worktree", "error", err)
		return
	}
	git.Run(ctx, repo, "branch", "-D", "--", stringValue(tree["branch"]))
	d.db.Exec("DELETE FROM worktrees WHERE id=?", tree["id"])
}

func (d *Server) acceptGoal(id string) (object, error) {
	defer lockGoal(id)()
	g, err := d.db.Get("goals", id)
	if err != nil {
		return nil, err
	}
	if g["candidate"] != nil {
		return nil, conflict("a goal with a candidate must be merged")
	}
	return d.moveGoal(id, goal.Met, goal.Done, func(v object) { v["outcome"], v["closed_at"] = "accepted", timestamp() }, "you")
}

func (d *Server) merge(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	if input["strategy"] != "squash" || stringValue(input["candidate_sha"]) == "" {
		return bad("strategy must be squash and candidate_sha is required")
	}
	g, commit, err := d.mergeGoal(r.Context(), r.PathValue("goal_id"), stringValue(input["candidate_sha"]), stringValue(input["message"]))
	if err != nil {
		return err
	}
	reply(w, 200, object{"goal": g, "commit": commit})
	return nil
}

func (d *Server) accept(w http.ResponseWriter, r *http.Request, _ string) error {
	g, err := d.acceptGoal(r.PathValue("goal_id"))
	if err != nil {
		return err
	}
	reply(w, 200, object{"goal": g})
	return nil
}

func (d *Server) reopen(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	brief := stringValue(input["text"])
	if brief == "" {
		brief = stringValue(input["brief"])
	}
	if brief == "" {
		return bad("brief is required")
	}
	id := r.PathValue("goal_id")
	defer lockGoal(id)()
	agent := d.lastEditor(id)
	if agent == "" {
		return conflict("the goal has no editing agent to reopen with")
	}
	g, err := d.moveGoal(id, goal.Met, goal.Active, nil, "you")
	if err != nil {
		return err
	}
	d.addIssue(d.ctx, id, goal.IssueSpec{Key: "followup-" + newID("k"), Agent: agent, Kind: "edit", Source: stringValue(sub(g, "candidate")["source_id"]), Title: "Follow-up", Brief: brief})
	reply(w, 200, g)
	return nil
}

func (d *Server) extendLimits(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	id := r.PathValue("goal_id")
	_, err = d.moveGoal(id, goal.Blocked, goal.Active, func(v object) {
		limits := sub(v, "limits")
		if limits == nil {
			limits = map[string]any{}
			v["limits"] = limits
		}
		for _, key := range []string{"minutes", "tokens"} {
			if n, ok := input[key].(float64); ok && int(n) > num(limits[key]) {
				limits[key] = int(n)
			}
		}
	}, "you")
	if err != nil {
		return err
	}
	if err := d.exec.Start(d.ctx, id); err != nil {
		return err
	}
	return d.replyGoal(w, 200, id)
}

func (d *Server) rerun(w http.ResponseWriter, r *http.Request, _ string) error {
	c, err := d.db.Get("checks", r.PathValue("check_id"))
	if err != nil {
		return err
	}
	goalID := stringValue(c["goal_id"])
	defer lockGoal(goalID)()
	g, err := d.db.Get("goals", goalID)
	if err != nil {
		return err
	}
	switch g["state"] {
	case "met":
		if _, err := d.moveGoal(goalID, goal.Met, goal.Active, nil, "you"); err != nil {
			return err
		}
		if _, err := d.moveGoal(goalID, goal.Active, goal.Checking, nil, "you"); err != nil {
			return err
		}
	case "checking":
	default:
		return conflict("goal is " + stringValue(g["state"]) + ", not checking or met")
	}
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		d.runChecks(d.ctx, goalID, stringValue(c["id"]))
	}()
	reply(w, 202, c)
	return nil
}

func (d *Server) resolveNote(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	action, goalID, noteID := stringValue(input["action"]), r.PathValue("goal_id"), r.PathValue("note_id")
	if action != "fix" && action != "accept" {
		return bad("action must be fix or accept")
	}
	defer lockGoal(goalID)()
	g, err := d.db.Get("goals", goalID)
	if err != nil {
		return err
	}
	issues, err := d.db.List("issues", goalID)
	if err != nil {
		return err
	}
	var review object
	var note map[string]any
	for _, j := range issues {
		notes, _ := j["review_notes"].([]any)
		for _, n := range notes {
			if m, _ := n.(map[string]any); j["kind"] == "review" && m["id"] == noteID {
				review, note = j, m
			}
		}
	}
	if note == nil {
		return problem{404, "not_found", "Review note not found"}
	}
	agent := d.lastEditor(goalID)
	if id := stringValue(input["agent_id"]); id != "" {
		agent = d.agentName(id)
	}
	if action == "fix" && (agent == "" || (g["state"] != "checking" && g["state"] != "met")) {
		return conflict("a fix needs a checking or met goal and an editing agent")
	}
	state := map[string]string{"fix": "fix", "accept": "accepted"}[action]
	if _, err := d.patch("issues", stringValue(review["id"]), func(v object) {
		notes, _ := v["review_notes"].([]any)
		for _, n := range notes {
			if m, _ := n.(map[string]any); m["id"] == noteID {
				m["state"] = state
			}
		}
	}, ""); err != nil {
		return err
	}
	if action == "accept" {
		d.acceptedReview(r.Context(), goalID, review)
		reply(w, 200, object{"issue": nil})
		return nil
	}
	if _, err := d.moveGoal(goalID, goal.GoalState(stringValue(g["state"])), goal.Active, nil, "you"); err != nil {
		return err
	}
	brief := "Fix this review note:\n" + stringValue(note["file"]) + ": " + stringValue(note["text"])
	issueID := d.addIssue(d.ctx, goalID, goal.IssueSpec{Key: "fix-" + newID("k"), Wake: "review_returned", Agent: agent, Kind: "edit", Source: stringValue(sub(g, "candidate")["source_id"]), Title: "Fix review note", Brief: brief})
	issue, _ := d.db.Get("issues", issueID)
	if issue == nil {
		issue = object{"id": issueID}
	}
	reply(w, 200, object{"issue": publicIssue(issue)})
	return nil
}

// acceptedReview passes a review check that failed only on notes once none is left open or queued for a fix.
func (d *Server) acceptedReview(ctx context.Context, goalID string, review object) {
	issue, err := d.db.Get("issues", stringValue(review["id"]))
	if err != nil || sub(issue, "report")["verdict"] != "changes" {
		return
	}
	notes, _ := issue["review_notes"].([]any)
	for _, n := range notes {
		if m, _ := n.(map[string]any); m["state"] != "accepted" {
			return
		}
	}
	checks, _ := d.db.List("checks", goalID)
	for _, c := range checks {
		if sub(c, "spec")["issue_id"] == review["id"] {
			d.setCheck(stringValue(c["id"]), func(v object) { v["state"] = "passed" })
		}
	}
	d.settle(ctx, goalID)
}

func (d *Server) checkAnswer(session, text, _ string) (string, bool, error) {
	word := strings.ToLower(strings.Trim(strings.TrimSpace(text), ".!"))
	if word != "merge it" && word != "merge" && word != "accept" {
		return "", false, nil
	}
	rows, err := d.db.Query("SELECT id FROM goals WHERE state='met' AND json_extract(data,'$.session_id')=?", session)
	if err != nil {
		return "", false, err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return "", false, err
		}
		ids = append(ids, id)
	}
	rows.Close()
	if len(ids) != 1 {
		return "", false, nil
	}
	g, err := d.db.Get("goals", ids[0])
	if err != nil {
		return "", false, err
	}
	sha := stringValue(sub(g, "candidate")["sha"])
	switch {
	case word == "accept" && g["candidate"] == nil:
		_, err = d.acceptGoal(ids[0])
		return ids[0], err == nil, err
	case word != "accept" && d.mergeReady(g, sha) == nil:
		d.workers.Add(1)
		go func() {
			defer d.workers.Done()
			if _, _, err := d.mergeGoal(d.ctx, ids[0], sha, ""); err != nil {
				d.log.Error("merge by text", "goal", ids[0], "error", err)
			}
		}()
		return ids[0], true, nil
	}
	return "", false, nil
}
