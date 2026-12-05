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

// run owns one job from starting to its final state; the loop only sees the result in the database.
func (x *executor) run(g, job object) {
	d := x.d
	defer d.workers.Done()
	goalID, jobID := stringValue(g["id"]), stringValue(job["id"])
	ctx, cancel := context.WithCancel(d.ctx)
	defer cancel()
	jr := &jobRun{cancel: cancel}
	x.mu.Lock()
	x.live[jobID] = jr
	x.mu.Unlock()
	defer func() {
		x.mu.Lock()
		delete(x.live, jobID)
		x.mu.Unlock()
	}()
	from, to, reason := x.work(ctx, jr, g, job)
	if d.ctx.Err() != nil {
		return
	}
	var reasonValue any
	if reason != "" {
		reasonValue = reason
	}
	if _, err := d.moveJob(jobID, from, to, func(v object) { v["reason"] = reasonValue }); err != nil {
		if _, err := d.moveJob(jobID, goal.JobCancelling, goal.JobCancelled, nil); err != nil {
			d.log.Error("end job", "job", jobID, "error", err)
		}
	}
	if job["kind"] == "review" && to != goal.JobCancelled {
		d.checker.JobEnded(d.ctx, goalID, jobID)
	}
	x.wake(goalID)
}

func (x *executor) work(ctx context.Context, jr *jobRun, g, job object) (from, to goal.JobState, reason string) {
	d := x.d
	from = goal.JobStarting
	jobID, sessionID, goalID := stringValue(job["id"]), stringValue(g["session_id"]), stringValue(g["id"])
	fail := func(err error) (goal.JobState, goal.JobState, string) { return from, goal.JobFailed, err.Error() }
	agent, err := d.db.Get("agents", stringValue(job["agent_id"]))
	if err != nil {
		return fail(err)
	}
	agentID := stringValue(agent["id"])
	e, ok := d.engines[stringValue(agent["engine_id"])]
	if !ok {
		return fail(errors.New("engine is not available"))
	}
	readOnly := job["kind"] != "edit"
	if readOnly && !e.ReadOnly {
		return fail(errors.New("engine_unsupported: " + e.Name + " has no read-only mode for review and read jobs"))
	}
	cwd, release, err := d.jobDir(g, job, sessionID)
	if err != nil {
		return fail(err)
	}
	defer release()
	sources, err := d.db.List("sources", stringValue(g["space_id"]))
	if err != nil {
		return fail(err)
	}
	checks, err := d.db.List("checks", stringValue(g["id"]))
	if err != nil {
		return fail(err)
	}
	skills, _ := parseList(agent["skills"])
	prompt := chat.Compose(agentID, stringValue(agent["name"]), stringValue(agent["role"]), stringValue(agent["soul"]), skills, sources, nil)
	prompt += "\nJob: " + stringValue(job["title"]) + "\n" + stringValue(job["brief"]) + "\n\nDone when:\n"
	for _, c := range checks {
		prompt += fmt.Sprintf("- %v: %s\n", c["kind"], encode(c["spec"]))
	}
	start := time.Now()
	defer d.span(sessionID, agentID, "job", start)
	// startEngine keys engine_sessions by agent id; the job id keeps a job from replacing the chat's native session.
	live, _, err := d.startEngine(ctx, e, cwd, sessionID, jobID, &mcp.Session{SessionID: sessionID, SpaceID: stringValue(g["space_id"]), AgentID: agentID, JobID: jobID}, readOnly)
	if err != nil {
		return fail(err)
	}
	defer func() {
		live.close()
		_, _ = d.db.Exec("DELETE FROM engine_sessions WHERE session_id=? AND agent_id=?", sessionID, jobID)
	}()
	p, native := live.peer, live.native
	x.mu.Lock()
	jr.peer, jr.native = p, native
	x.mu.Unlock()
	if _, err := d.moveJob(jobID, goal.JobStarting, goal.JobRunning, nil); err != nil {
		return goal.JobCancelling, goal.JobCancelled, ""
	}
	from = goal.JobRunning

	reply := newMessage(sessionID, object{"kind": "agent", "agent_id": agentID}, object{"type": "text", "text": ""})
	var text strings.Builder
	created := false
	tools := map[string]object{}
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
				result := x.permission(permissionCtx, jobID, sessionID, agentID, native, msg.Params)
				if permissionCtx.Err() == nil {
					_ = p.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
				}
			}()
		default:
			return p.Reject(msg)
		}
		return nil
	}
	result, err := p.Call(ctx, "session/prompt", object{"sessionId": native, "prompt": []object{{"type": "text", "text": prompt}}}, incoming)
	cancelPermissions()
	permissions.Wait()
	if created {
		if cerr := d.transaction(func(tx *sql.Tx) error { return updateMessage(tx, "message.completed", reply, reply) }); cerr != nil {
			d.log.Error("complete job message", "job", jobID, "error", cerr)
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
	if tokens := usageTokens(outcome.Usage); decoded && tokens > 0 {
		if uerr := d.transaction(func(tx *sql.Tx) error {
			if _, err := tx.Exec("UPDATE jobs SET data=json_set(data,'$.usage',json(?)) WHERE id=?", encode(outcome.Usage), jobID); err != nil {
				return err
			}
			_, err := tx.Exec("UPDATE goals SET data=json_set(data,'$.used.tokens',coalesce(json_extract(data,'$.used.tokens'),0)+?) WHERE id=?", tokens, goalID)
			return err
		}); uerr != nil {
			d.log.Error("record job usage", "job", jobID, "error", uerr)
		}
	}
	if !decoded || outcome.Reason != "end_turn" {
		return fail(fmt.Errorf("stop_%s", outcome.Reason))
	}
	if live.revoke == nil {
		return from, goal.JobDone, ""
	}
	current, err := d.db.Get("jobs", jobID)
	if err != nil {
		return fail(err)
	}
	report, _ := current["report"].(map[string]any)
	switch {
	case report == nil:
		return from, goal.JobFailed, "no job_report"
	case report["status"] == "blocked":
		return from, goal.JobBlocked, stringValue(report["reason"])
	}
	return from, goal.JobDone, ""
}

// jobDir returns the job's working directory and a release func. Review jobs get a detached checkout of the candidate sha
// that checks approved, so the reviewer can neither see later edits nor change what gets merged.
func (d *Server) jobDir(g, job object, sessionID string) (string, func(), error) {
	none := func() {}
	if c, _ := g["candidate"].(map[string]any); c != nil {
		source, err := d.db.Get("sources", stringValue(c["source_id"]))
		if err != nil {
			return "", none, err
		}
		if sha := stringValue(c["sha"]); job["kind"] == "review" && sha != "" {
			repo, dir := stringValue(source["path"]), filepath.Join(d.root, "worktrees", "rev_"+stringValue(job["id"]))
			ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
			defer cancel()
			if _, err := git.Run(ctx, repo, "worktree", "add", "--detach", dir, sha); err != nil {
				return "", none, err
			}
			return dir, func() {
				clean, cancel := context.WithTimeout(context.Background(), 10*time.Second)
				defer cancel()
				if _, err := git.Run(clean, repo, "worktree", "remove", "--force", dir); err != nil {
					os.RemoveAll(dir)
				}
			}, nil
		}
		// TODO: read jobs still share the candidate checkout; pin them like reviews once they need a stable snapshot
		tree, err := d.db.Get("worktrees", stringValue(c["worktree_id"]))
		return stringValue(tree["path"]), none, err
	}
	if id := stringValue(job["source_id"]); id != "" {
		source, err := d.db.Get("sources", id)
		if err != nil {
			return "", none, err
		}
		if path := stringValue(source["path"]); path != "" {
			return path, none, nil
		}
	}
	dir := filepath.Join(d.root, "sessions", sessionID)
	return dir, none, os.MkdirAll(dir, 0o700)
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

// permission is requestPermission with the job id on the stored request and the job moved to awaiting_permission meanwhile.
func (x *executor) permission(ctx context.Context, jobID, session, agent, native string, params json.RawMessage) object {
	d := x.d
	cancelled := object{"outcome": object{"outcome": "cancelled"}}
	var request struct {
		SessionID string          `json:"sessionId"`
		ToolCall  json.RawMessage `json:"toolCall"`
		Options   []struct {
			ID   string `json:"optionId"`
			Name string `json:"name"`
			Kind string `json:"kind"`
		} `json:"options"`
	}
	if err := json.Unmarshal(params, &request); err != nil || request.SessionID != native || ctx.Err() != nil {
		return cancelled
	}
	pending := &approval{options: map[string]bool{}, kinds: map[string]string{}, done: make(chan object, 1)}
	for _, option := range request.Options {
		if option.ID == "" || pending.options[option.ID] {
			return cancelled
		}
		pending.options[option.ID], pending.kinds[option.ID] = true, option.Kind
	}
	var toolCall object
	if len(pending.options) == 0 || json.Unmarshal(request.ToolCall, &toolCall) != nil {
		return cancelled
	}
	start := time.Now()
	defer d.span(session, agent, "permission_wait", start)
	id := newID("prm")
	value := object{"id": id, "session_id": session, "agent_id": agent, "job_id": jobID, "tool_call": toolCall, "options": request.Options,
		"state": "pending", "outcome": nil, "answered_by": nil, "requested_at": timestamp(), "expires_at": start.Add(5 * time.Minute).UTC().Format(time.RFC3339Nano)}
	d.mu.Lock()
	err := d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("INSERT INTO permissions(id,session_id,state,data) VALUES(?,?,'pending',?)", id, session, encode(value)); err != nil {
			return err
		}
		if err := emit(tx, "needs", "permission.requested", value); err != nil {
			return err
		}
		if err := emit(tx, "session:"+session, "permission.requested", value); err != nil {
			return err
		}
		return addMessage(tx, newMessage(session, object{"kind": "system"}, object{"type": "card", "card": "permission", "ref": id}))
	})
	if err == nil {
		d.permissions[id] = pending
	}
	d.mu.Unlock()
	if err != nil {
		d.log.Error("record permission", "error", err)
		return cancelled
	}
	_, _ = d.moveJob(jobID, goal.JobRunning, goal.JobAwaitingPermission, nil)
	defer func() { _, _ = d.moveJob(jobID, goal.JobAwaitingPermission, goal.JobRunning, nil) }()
	timer := time.NewTimer(time.Until(start.Add(5 * time.Minute)))
	defer timer.Stop()
	outcome := "cancelled"
	select {
	case result := <-pending.done:
		return result
	case <-ctx.Done():
	case <-timer.C:
		outcome = "timed_out"
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	if _, ok := d.permissions[id]; !ok {
		return <-pending.done
	}
	delete(d.permissions, id)
	if err := d.transaction(func(tx *sql.Tx) error { return resolvePermission(tx, value, outcome, "", "") }); err != nil {
		d.log.Error("resolve expired permission", "error", err)
	}
	return cancelled
}

func usageTokens(usage map[string]any) int64 {
	if total, _ := usage["totalTokens"].(float64); total > 0 {
		return int64(total)
	}
	in, _ := usage["inputTokens"].(float64)
	out, _ := usage["outputTokens"].(float64)
	return int64(in + out)
}
