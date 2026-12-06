package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"

	"factory/internal/acp"
	"factory/internal/chat"
	"factory/internal/git"
	"factory/internal/goal"
	"factory/internal/mcp"
)

// run owns one issue from starting to its final state; the loop only sees the result in the database.
func (x *executor) run(g, issue object) {
	d := x.d
	defer d.workers.Done()
	goalID, issueID := stringValue(g["id"]), stringValue(issue["id"])
	ctx, cancel := context.WithCancel(d.ctx)
	defer cancel()
	jr := &issueRun{cancel: cancel, commentCursor: issueNumber(issue, "comment_cursor")}
	x.mu.Lock()
	x.live[issueID] = jr
	x.mu.Unlock()
	key := issueEngineKey(issueID, stringValue(issue["agent_id"]))
	keep, terminal := false, false
	defer func() {
		x.mu.Lock()
		cancelled := jr.cancelled
		retain := keep && !cancelled && d.ctx.Err() == nil
		if retain && jr.engine != nil {
			d.keepLive(key, jr.engine)
		}
		if x.live[issueID] == jr {
			delete(x.live, issueID)
		}
		x.mu.Unlock()
		if !retain && jr.engine != nil {
			jr.engine.close()
		}
		if terminal || cancelled {
			d.forgetIssueSession(stringValue(g["session_id"]), key)
		}
		x.wakeAgentQueues()
	}()
	from, to, reason := x.work(ctx, jr, g, issue)
	if d.ctx.Err() != nil {
		return
	}
	var reasonValue any
	if reason != "" {
		reasonValue = reason
	}
	if _, err := d.moveIssue(issueID, from, to, func(v object) {
		v["reason"], v["comment_cursor"] = reasonValue, jr.commentCursor
		if to == goal.IssuePending {
			v["report"], v["wake_reason"] = nil, nil
		}
	}, "agent:"+stringValue(issue["agent_id"])); errors.Is(err, errPendingComment) {
		to = goal.IssuePending
		if _, err := d.moveIssue(issueID, from, to, func(v object) {
			v["report"], v["comment_cursor"] = nil, jr.commentCursor
		}); err != nil {
			to = goal.IssueCancelled
			_, _ = d.moveIssue(issueID, goal.IssueCancelling, goal.IssueCancelled, nil)
		}
	} else if err != nil {
		to = goal.IssueCancelled
		if _, err := d.moveIssue(issueID, goal.IssueCancelling, goal.IssueCancelled, nil); err != nil {
			d.log.Error("end issue", "issue", issueID, "error", err)
		}
	}
	if issue["kind"] == "review" && to != goal.IssueCancelled && to != goal.IssuePending {
		d.checker.IssueEnded(d.ctx, goalID, issueID)
	}
	keep = to == goal.IssuePending || to == goal.IssueBlocked
	terminal = to == goal.IssueDone || to == goal.IssueCancelled
}

func (x *executor) work(ctx context.Context, jr *issueRun, g, issue object) (from, to goal.IssueState, reason string) {
	d := x.d
	from = goal.IssueStarting
	issueID, sessionID, goalID := stringValue(issue["id"]), stringValue(g["session_id"]), stringValue(g["id"])
	fail := func(err error) (goal.IssueState, goal.IssueState, string) { return from, goal.IssueFailed, err.Error() }
	agent, err := d.db.Get("agents", stringValue(issue["agent_id"]))
	if err != nil {
		return fail(err)
	}
	agentID := stringValue(agent["id"])
	e, ok := d.engine(stringValue(agent["engine_id"]))
	if !ok {
		return fail(errors.New("engine is not available"))
	}
	readOnly := issue["kind"] != "edit"
	if readOnly && !e.ReadOnly {
		return fail(errors.New("engine_unsupported: " + e.Name + " has no read-only mode for review and read issues"))
	}
	sources, err := d.db.List("sources", stringValue(g["space_id"]))
	if err != nil {
		return fail(err)
	}
	checks, err := d.db.List("checks", stringValue(g["id"]))
	if err != nil {
		return fail(err)
	}
	skills, _ := parseList(agent["skills"])
	notes := d.retrieveNotes(stringValue(g["space_id"]), agentID, stringValue(issue["title"])+"\n"+stringValue(issue["brief"]))
	prompt := chat.Compose(agentID, stringValue(agent["name"]), stringValue(agent["role"]), stringValue(agent["soul"]), skills, notes, sources, nil)
	prompt += "\nIssue: " + stringValue(issue["title"]) + "\n" + stringValue(issue["brief"]) + "\n\nDone when:\n"
	for _, c := range checks {
		prompt += fmt.Sprintf("- %v: %s\n", c["kind"], encode(c["spec"]))
	}
	prompt += "\nBefore you end your turn, call issue_report: status done with a short summary, or status blocked with the reason. The issue fails if you end without it.\n"
	start := time.Now()
	defer d.recordSpan(sessionID, stringValue(g["id"]), issueID, agentID, "issue", "unset", start)
	defer d.trackAgent(agentID, issueID, "working", stringValue(issue["title"]))()
	key := issueEngineKey(issueID, agentID)
	live := d.takeLive(key)
	if live != nil && !live.matches(e) {
		live.close()
		d.forgetIssueSession(sessionID, key)
		live = nil
	}
	if live == nil {
		cwd, release, err := d.issueDir(ctx, g, issue, sessionID)
		if err != nil {
			return fail(err)
		}
		live, _, err = d.startEngine(ctx, e, cwd, sessionID, agentID, &mcp.Session{SessionID: sessionID, SpaceID: stringValue(g["space_id"]), AgentID: agentID, IssueID: issueID}, readOnly)
		if err != nil {
			release()
			return fail(err)
		}
		live.release = release
	}
	jr.engine = live
	p, native := live.peer, live.native
	x.mu.Lock()
	jr.peer, jr.native = p, native
	x.mu.Unlock()
	if _, err := d.moveIssue(issueID, goal.IssueStarting, goal.IssueRunning, nil, "agent:"+agentID); err != nil {
		return goal.IssueCancelling, goal.IssueCancelled, ""
	}
	from = goal.IssueRunning

	stats := newTurnStats()
	reply := newMessage(sessionID, object{"kind": "agent", "agent_id": agentID}, object{"type": "text", "text": ""})
	var text strings.Builder
	created := false
	tools := map[string]object{}
	toolStarted := map[string]time.Time{}
	permissionCtx, cancelPermissions := context.WithCancel(ctx)
	defer cancelPermissions()
	var permissions sync.WaitGroup
	incoming := func(msg acp.Message) error {
		switch msg.Method {
		case "session/update":
			var update struct {
				SessionID string `json:"sessionId"`
				Update    object
			}
			if err := json.Unmarshal(msg.Params, &update); err != nil {
				return err
			}
			if update.SessionID != native {
				return nil
			}
			u := update.Update
			stats.observe(u)
			switch u["sessionUpdate"] {
			case "agent_message_chunk":
				content, _ := u["content"].(map[string]any)
				delta := stringValue(content["text"])
				if delta == "" {
					return nil
				}
				return d.transaction(func(tx *sql.Tx) error {
					if !created {
						if err := addMessage(tx, reply); err != nil {
							return err
						}
						created = true
					}
					text.WriteString(delta)
					reply["parts"] = []object{{"type": "text", "text": text.String()}}
					return updateMessage(tx, "message.delta", reply, object{"message_id": reply["id"], "part_index": 0, "append": delta})
				})
			case "tool_call", "tool_call_update":
				key := stringValue(u["toolCallId"])
				if key == "" {
					return nil
				}
				status := stringValue(u["status"])
				if status == "completed" || status == "failed" {
					if started, ok := toolStarted[key]; ok {
						spanStatus := "ok"
						if status == "failed" {
							spanStatus = "error"
						}
						d.recordSpan(sessionID, stringValue(g["id"]), issueID, agentID, "tool_call", spanStatus, started)
						delete(toolStarted, key)
					}
				} else if _, active := toolStarted[key]; !active {
					toolStarted[key] = time.Now()
				}
				return d.transaction(func(tx *sql.Tx) error {
					message, exists := tools[key]
					if !exists {
						message = newMessage(sessionID, object{"kind": "agent", "agent_id": agentID}, object{"type": "tool", "tool_call_id": key})
						tools[key] = message
					}
					part := message["parts"].([]object)[0]
					for _, field := range []string{"kind", "title", "status"} {
						if value := stringValue(u[field]); value != "" {
							part[field] = value
						}
					}
					if !exists {
						return addMessage(tx, message)
					}
					return updateMessage(tx, "message.completed", message, message)
				})
			}
		case "session/request_permission":
			if len(msg.ID) == 0 {
				return nil
			}
			if result, ok := readOnlyReject(readOnly, msg.Params); ok {
				return p.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
			}
			permissions.Add(1)
			go func() {
				defer permissions.Done()
				result := stats.timed(func() object {
					return d.requestPermission(permissionCtx, issueID, sessionID, agentID, live.engineID, live.revision, native, msg.Params)
				})
				if permissionCtx.Err() == nil {
					_ = p.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
				}
			}()
		default:
			return p.Reject(msg)
		}
		return nil
	}
	wake, cursor, err := d.issueWake(issueID)
	if err != nil {
		return fail(err)
	}
	prompt += "\n\nWake: " + encode(wake)
	if runID := stringValue(issue["run_id"]); runID != "" {
		if _, err := d.db.Exec("UPDATE runs SET data=json_set(data,'$.wake',json(?)) WHERE id=?", encode(wake), runID); err != nil {
			return fail(err)
		}
	}
	result, err := p.Call(ctx, "session/prompt", object{"sessionId": native, "prompt": []object{{"type": "text", "text": prompt}}}, incoming)
	cancelPermissions()
	permissions.Wait()
	d.endRun(stringValue(issue["run_id"]), stats, live, g, wake, result, err)
	if created {
		if cerr := d.transaction(func(tx *sql.Tx) error { return updateMessage(tx, "message.completed", reply, reply) }); cerr != nil {
			d.log.Error("complete issue message", "issue", issueID, "error", cerr)
		}
	}
	if err != nil {
		return fail(err)
	}
	var outcome struct {
		Reason string         `json:"stopReason"`
		Usage  map[string]any `json:"usage"`
	}
	decoded := json.Unmarshal(result, &outcome) == nil
	if decoded {
		if uerr := d.transaction(func(tx *sql.Tx) error {
			if runID := stringValue(issue["run_id"]); runID != "" {
				if _, err := tx.Exec("UPDATE runs SET data=json_set(data,'$.stop_reason',?,'$.usage',json(?)) WHERE id=?",
					outcome.Reason, encode(outcome.Usage), runID); err != nil {
					return err
				}
			}
			if tokens := goalTokens(outcome.Usage); tokens > 0 {
				if _, err := tx.Exec("UPDATE issues SET data=json_set(data,'$.usage',json(?)) WHERE id=?", encode(outcome.Usage), issueID); err != nil {
					return err
				}
				_, err := tx.Exec("UPDATE goals SET data=json_set(data,'$.used.tokens',coalesce(json_extract(data,'$.used.tokens'),0)+?) WHERE id=?", tokens, goalID)
				return err
			}
			return nil
		}); uerr != nil {
			return fail(uerr)
		}
	}
	if !decoded || outcome.Reason != "end_turn" {
		return fail(fmt.Errorf("stop_%s", outcome.Reason))
	}
	jr.commentCursor = cursor
	if live.revoke == nil {
		return from, goal.IssueDone, ""
	}
	var waiting bool
	if err := d.db.QueryRow("SELECT EXISTS(SELECT 1 FROM questions WHERE issue_id=? AND state='pending')", issueID).Scan(&waiting); err != nil {
		return fail(err)
	}
	if waiting {
		return from, goal.IssueBlocked, "Waiting for a user answer"
	}
	current, err := d.db.Get("issues", issueID)
	if err != nil {
		return fail(err)
	}
	report, _ := current["report"].(map[string]any)
	all, err := d.db.List("issues", goalID)
	if err != nil {
		return fail(err)
	}
	switch {
	case waitingOnSubIssues(current, all):
		return from, goal.IssuePending, ""
	case report == nil:
		return from, goal.IssueFailed, "no issue_report"
	case report["status"] == "blocked":
		return from, goal.IssueBlocked, stringValue(report["reason"])
	}
	return from, goal.IssueDone, ""
}

func issueEngineKey(issueID, agentID string) string {
	return "issue:" + issueID + "/" + agentID
}

func (d *Server) forgetIssueSession(sessionID, key string) {
	if _, err := d.db.Exec(`DELETE FROM engine_sessions
		WHERE session_id=? AND (agent_id=? OR substr(agent_id,1,length(?)+1)=?||'/')`, sessionID, key, key, key); err != nil {
		d.log.Error("forget issue ACP session", "error", err)
	}
}

func (d *Server) closeIssueEngine(issue object) {
	key := issueEngineKey(stringValue(issue["id"]), stringValue(issue["agent_id"]))
	if live := d.takeLive(key); live != nil {
		live.close()
	}
	g, err := d.db.Get("goals", stringValue(issue["goal_id"]))
	if err == nil {
		d.forgetIssueSession(stringValue(g["session_id"]), key)
	}
}

func (d *Server) issueDir(ctx context.Context, g, issue object, sessionID string) (string, func(), error) {
	none := func() {}
	if c := sub(g, "candidate"); c != nil && issue["kind"] != "read" {
		if sha := stringValue(c["sha"]); issue["kind"] == "review" && sha != "" {
			source, err := d.db.Get("sources", stringValue(c["source_id"]))
			if err != nil {
				return "", none, err
			}
			return d.detachedIssueDir(ctx, stringValue(source["path"]), sha, "rev_")
		}
		tree, err := d.db.Get("worktrees", stringValue(c["worktree_id"]))
		return stringValue(tree["path"]), none, err
	}
	if id := stringValue(issue["source_id"]); id != "" {
		source, err := d.db.Get("sources", id)
		if err != nil {
			return "", none, err
		}
		if issue["kind"] == "read" && source["kind"] == "repo" {
			return d.detachedIssueDir(ctx, stringValue(source["path"]), "refs/heads/"+stringValue(source["base_branch"]), "read_")
		}
		if path := stringValue(source["path"]); path != "" {
			return path, none, nil
		}
	}
	dir := filepath.Join(d.root, "sessions", sessionID)
	return dir, none, os.MkdirAll(dir, 0o700)
}

func (d *Server) detachedIssueDir(ctx context.Context, repo, ref, prefix string) (string, func(), error) {
	ctx, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()
	dir := filepath.Join(d.root, "worktrees", prefix+newID("wt"))
	if _, err := git.Run(ctx, repo, "worktree", "add", "--detach", dir, ref); err != nil {
		return "", nil, err
	}
	return dir, func() {
		clean, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		if _, err := git.Run(clean, repo, "worktree", "remove", "--force", dir); err != nil {
			os.RemoveAll(dir)
		}
	}, nil
}

// readOnlyReject answers an edit, delete, move or execute permission request with the engine's reject option.
func readOnlyReject(readOnly bool, params json.RawMessage) (object, bool) {
	var request struct {
		ToolCall struct {
			Kind string `json:"kind"`
		} `json:"toolCall"`
		Options []struct {
			ID   string `json:"optionId"`
			Kind string `json:"kind"`
		} `json:"options"`
	}
	if !readOnly || json.Unmarshal(params, &request) != nil || !slices.Contains([]string{"edit", "delete", "move", "execute"}, request.ToolCall.Kind) {
		return nil, false
	}
	for _, o := range request.Options {
		if strings.HasPrefix(o.Kind, "reject") {
			return object{"outcome": object{"outcome": "selected", "optionId": o.ID}}, true
		}
	}
	return object{"outcome": object{"outcome": "cancelled"}}, true
}

// goalTokens is what a turn costs against a goal's token limit: cache reads count at 10%, their price ratio.
func goalTokens(usage map[string]any) int64 {
	cached, _ := usage["cachedReadTokens"].(float64)
	if total, _ := usage["totalTokens"].(float64); total > 0 {
		return max(int64(total)-int64(cached)+int64(cached/10), 0)
	}
	return usageTokens(usage) + int64(cached/10)
}

func usageTokens(usage map[string]any) int64 {
	if total, _ := usage["totalTokens"].(float64); total > 0 {
		return int64(total)
	}
	in, _ := usage["inputTokens"].(float64)
	out, _ := usage["outputTokens"].(float64)
	return int64(in + out)
}
