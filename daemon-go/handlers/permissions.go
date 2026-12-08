package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"net/http"
	"strings"
	"time"

	"factory/internal/goal"
	"factory/internal/store"
)

type approval struct {
	options map[string]bool
	kinds   map[string]string
	done    chan object
	ruleKey *permissionRuleKey
}

func (d *Server) requestPermission(ctx context.Context, issue, session, agent, engine, revision, native string, params json.RawMessage) object {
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
	if len(pending.options) == 0 {
		return cancelled
	}
	start := time.Now()
	id := newID("prm")
	var toolCall object
	if err := json.Unmarshal(request.ToolCall, &toolCall); err != nil {
		return cancelled
	}
	value := object{"id": id, "session_id": session, "agent_id": agent, "tool_call": toolCall, "options": request.Options,
		"state": "pending", "outcome": nil, "answered_by": nil, "requested_at": timestamp(), "expires_at": start.Add(5 * time.Minute).UTC().Format(time.RFC3339Nano)}
	if issue != "" {
		value["issue_id"] = issue
	}
	d.mu.Lock()
	pending.ruleKey = d.ruleKey(session, issue, agent, engine, revision, toolCall)
	option := ""
	for _, entry := range request.Options {
		if entry.Kind == "allow_once" {
			option = entry.ID
			break
		}
	}
	value["can_remember"] = pending.ruleKey != nil
	if rule := d.matchingRule(pending.ruleKey); rule != "" && option != "" && ctx.Err() == nil {
		value["rule_id"], value["state"], value["outcome"], value["selected_option_id"] = rule, "resolved", "selected", option
		err := d.transaction(func(tx *sql.Tx) error {
			if _, err := tx.Exec("INSERT INTO permissions(id,session_id,state,data) VALUES(?,?,'resolved',?)", id, session, encode(value)); err != nil {
				return err
			}
			return addMessage(tx, newMessage(session, object{"kind": "system"}, object{"type": "card", "card": "permission", "ref": id}))
		})
		d.mu.Unlock()
		if err != nil {
			d.log.Error("record automatic permission", "error", err)
			return cancelled
		}
		d.permissionActivity(value, "daemon", "permission.resolved", object{"outcome": "selected", "rule_id": rule})
		return object{"outcome": object{"outcome": "selected", "optionId": option}}
	}
	defer d.recordSpan(session, "", issue, agent, "permission_wait", "unset", start)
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
	d.permissionActivity(value, "agent:"+agent, "permission.requested", nil)
	defer d.trackAgent(agent, id, "waiting", "Waiting for approval")()
	if issue != "" {
		_, _ = d.moveIssue(issue, goal.IssueRunning, goal.IssueAwaitingPermission, nil, "agent:"+agent)
		defer func() {
			_, _ = d.moveIssue(issue, goal.IssueAwaitingPermission, goal.IssueRunning, nil, "agent:"+agent)
		}()
	}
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
	if err := d.transaction(func(tx *sql.Tx) error {
		return resolvePermission(tx, value, outcome, "", "")
	}); err != nil {
		d.log.Error("resolve expired permission", "error", err)
	} else {
		d.permissionActivity(value, "daemon", "permission.resolved", object{"outcome": outcome})
	}
	return cancelled
}

func resolvePermission(tx *sql.Tx, value object, outcome, option, device string) error {
	value["state"], value["outcome"] = "resolved", outcome
	result := object{"permission_id": value["id"], "outcome": outcome, "by": nil}
	if option != "" {
		value["selected_option_id"], result["option_id"] = option, option
	}
	if device != "" {
		value["answered_by"], result["by"] = device, device
	}
	if _, err := tx.Exec("UPDATE permissions SET state='resolved',data=? WHERE id=?", encode(value), value["id"]); err != nil {
		return err
	}
	if err := emit(tx, "needs", "permission.resolved", result); err != nil {
		return err
	}
	return emit(tx, "session:"+stringValue(value["session_id"]), "permission.resolved", result)
}

func (d *Server) answerPermission(w http.ResponseWriter, r *http.Request, device string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	option := stringValue(input["option_id"])
	remember, _ := input["remember"].(bool)
	if option == "" {
		return bad("Choose an option for this request")
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	value, err := d.answerLocked(r.PathValue("permission_id"), option, device, remember)
	if err != nil {
		return err
	}
	reply(w, 200, value)
	return nil
}

// answerLocked requires d.mu.
func (d *Server) answerLocked(id, option, device string, remember bool) (object, error) {
	value, err := store.ReadObject(d.db.QueryRow("SELECT data FROM permissions WHERE id=?", id))
	if err != nil {
		return nil, err
	}
	pending, ok := d.permissions[id]
	if !ok {
		return nil, problem{409, "already_answered", "This permission is closed"}
	}
	if !pending.options[option] {
		return nil, bad("The engine did not offer this option")
	}
	if remember && (pending.ruleKey == nil || !strings.HasPrefix(pending.kinds[option], "allow_")) {
		return nil, bad("A rule requires an allow option and a structured command")
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		if remember {
			if err := insertPermissionRule(tx, pending.ruleKey); err != nil {
				return err
			}
		}
		return resolvePermission(tx, value, "selected", option, device)
	}); err != nil {
		return nil, err
	}
	d.permissionActivity(value, "you", "permission.resolved", object{"outcome": "selected", "option_id": option})
	pending.done <- object{"outcome": object{"outcome": "selected", "optionId": option}}
	delete(d.permissions, id)
	return value, nil
}

var (
	yesWords = map[string]bool{"yes": true, "y": true, "ok": true, "okay": true, "allow": true, "approve": true, "run it": true, "run them": true, "yes please": true}
	noWords  = map[string]bool{"no": true, "n": true, "reject": true, "deny": true, "don't": true}
)

// textAnswer answers the session's only open permission card when text is a plain yes or no; requires d.mu.
func (d *Server) textAnswer(session, text, device string) (card string, answered bool, err error) {
	word := strings.ToLower(strings.Trim(strings.TrimSpace(text), ".!"))
	prefix := map[bool]string{true: "allow", false: "reject"}[yesWords[word]]
	if !yesWords[word] && !noWords[word] {
		return "", false, nil
	}
	rows, err := d.db.Query("SELECT id FROM permissions WHERE session_id=? AND state='pending'", session)
	if err != nil {
		return "", false, err
	}
	var open []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return "", false, err
		}
		open = append(open, id)
	}
	rows.Close()
	if len(open) != 1 || d.permissions[open[0]] == nil {
		return "", false, nil
	}
	pending := d.permissions[open[0]]
	option := ""
	for id, kind := range pending.kinds {
		if strings.HasPrefix(kind, prefix) && (option == "" || strings.HasSuffix(kind, "_once") || id < option) {
			option = id
		}
	}
	if option == "" {
		return "", false, nil
	}
	_, err = d.answerLocked(open[0], option, device, false)
	return open[0], err == nil, err
}

func (d *Server) listPermissions(w http.ResponseWriter, r *http.Request, _ string) error {
	state := r.URL.Query().Get("state")
	if state == "" {
		state = "pending"
	}
	if state != "pending" && state != "resolved" {
		return bad("state must be pending or resolved")
	}
	rows, err := d.db.Query("SELECT data FROM permissions WHERE state=? ORDER BY id", state)
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		item, err := store.ReadObject(rows)
		if err != nil {
			return err
		}
		items = append(items, item)
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}
func (d *Server) RecoverPermissions() error {
	return d.transaction(func(tx *sql.Tx) error {
		rows, err := tx.Query("SELECT data FROM permissions WHERE state='pending'")
		if err != nil {
			return err
		}
		var pending []object
		for rows.Next() {
			permission, err := store.ReadObject(rows)
			if err != nil {
				rows.Close()
				return err
			}
			pending = append(pending, permission)
		}
		if err := rows.Err(); err != nil {
			rows.Close()
			return err
		}
		rows.Close()
		for _, permission := range pending {
			if err := resolvePermission(tx, permission, "cancelled", "", ""); err != nil {
				return err
			}
			d.permissionActivity(permission, "daemon", "permission.resolved", object{"outcome": "cancelled"})
		}
		return nil
	})
}
