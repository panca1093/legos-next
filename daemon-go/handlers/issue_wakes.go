package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"time"

	"factory/internal/mcp"
	"factory/internal/store"
)

const commentDebounce = 175 * time.Millisecond

var errPendingComment = errors.New("the issue has a pending comment")
var errAgentBusy = errors.New("the agent already has an active run")

type admissionRefused string

func (e admissionRefused) Error() string { return string(e) }

// budgetNow is the gate's clock; the day boundary is local midnight on the node.
var budgetNow = time.Now

type budgetRefused struct {
	admissionRefused
	scopeID, key string
}

func (e budgetRefused) Unwrap() error { return e.admissionRefused }

func budgetReached(tx *sql.Tx, kind, id string, rec object) (budgetRefused, error) {
	b := sub(rec, "budget")
	maxTokens, _ := b["daily_tokens"].(float64)
	maxCost, _ := b["daily_cost"].(float64)
	if maxTokens <= 0 && maxCost <= 0 {
		return budgetRefused{}, nil
	}
	now := budgetNow()
	midnight := time.Date(now.Year(), now.Month(), now.Day(), 0, 0, 0, 0, now.Location())
	var tokens, cost float64
	if err := tx.QueryRow("SELECT coalesce(sum("+sqlTokens+"),0), coalesce(sum(json_extract(data,'$.cost')),0) FROM all_runs WHERE json_extract(data,'$.created_at')>=? AND json_extract(data,?)=?",
		midnight.UTC().Format(timeLayout), "$."+kind+"_id", id).Scan(&tokens, &cost); err != nil {
		return budgetRefused{}, err
	}
	what := ""
	if maxTokens > 0 && tokens >= maxTokens {
		what = "token"
	} else if maxCost > 0 && cost >= maxCost {
		what = "cost"
	}
	if what == "" {
		return budgetRefused{}, nil
	}
	return budgetRefused{admissionRefused("daily " + what + " budget reached for the " + kind), id, id + "|" + midnight.Format("2006-01-02") + "|" + encode(b)}, nil
}

func (d *Server) registerIssueComments(handle func(pattern string, auth bool, next endpoint)) {
	handle("GET /issues/{issue_id}/comments", true, d.issueComments)
	handle("POST /issues/{issue_id}/comments", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		input, err := body(w, r)
		if err != nil {
			return err
		}
		comment, err := d.addIssueComment(r.PathValue("issue_id"), stringValue(input["body"]), mcp.Session{})
		if err != nil {
			return err
		}
		reply(w, 201, comment)
		return nil
	})
	d.mcp.Handle("issue_comment", "Add context to an issue thread.",
		`{"type":"object","required":["issue_id","body"],"properties":{"issue_id":{"type":"string"},"body":{"type":"string"}}}`,
		func(_ context.Context, session mcp.Session, args json.RawMessage) (any, error) {
			var input struct {
				Issue string `json:"issue_id"`
				Body  string `json:"body"`
			}
			if err := json.Unmarshal(args, &input); err != nil {
				return nil, &mcp.ToolError{Code: "validation_failed", Message: "invalid arguments"}
			}
			comment, err := d.addIssueComment(input.Issue, input.Body, session)
			var p problem
			if errors.As(err, &p) {
				return nil, &mcp.ToolError{Code: p.code, Message: p.detail}
			}
			return comment, err
		})
}

func (d *Server) issueComments(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("issue_id")
	if _, err := d.db.Get("issues", id); err != nil {
		return err
	}
	items, err := d.commentsAfter(id, 0)
	if err == nil {
		reply(w, 200, object{"items": items})
	}
	return err
}

func (d *Server) commentsAfter(id string, after int64) ([]object, error) {
	rows, err := d.db.Query("SELECT data FROM issue_comments WHERE issue_id=? AND seq>? ORDER BY seq", id, after)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		item, err := store.ReadObject(rows)
		if err != nil {
			return nil, err
		}
		items = append(items, item)
	}
	return items, rows.Err()
}

func (d *Server) addIssueComment(id, body string, actor mcp.Session) (object, error) {
	body = strings.TrimSpace(body)
	if body == "" || len(body) > 8_000 {
		return nil, bad("comment body must be 1–8000 bytes")
	}
	comment := object{"id": newID("comment"), "issue_id": id, "body": body, "author": "user", "created_at": timestamp()}
	goalID, wake := "", false
	err := d.transaction(func(tx *sql.Tx) error {
		issue, err := store.ReadObject(tx.QueryRow("SELECT data FROM issues WHERE id=?", id))
		if err != nil {
			return err
		}
		goalID = stringValue(issue["goal_id"])
		goal, err := store.ReadObject(tx.QueryRow("SELECT data FROM goals WHERE id=?", goalID))
		if err != nil {
			return err
		}
		assignee, spaceID := stringValue(issue["agent_id"]), stringValue(issue["space_id"])
		if actor.AgentID != "" {
			var participant bool
			err := tx.QueryRow(`SELECT EXISTS(SELECT 1 FROM issues WHERE parent=? AND json_extract(data,'$.kind')='review' AND json_extract(data,'$.agent_id')=?)
			    OR EXISTS(SELECT 1 FROM sessions WHERE id=? AND json_extract(data,'$.lead_agent_id')=?)`,
				goalID, actor.AgentID, goal["session_id"], actor.AgentID).Scan(&participant)
			if err != nil {
				return err
			}
			if actor.SpaceID != spaceID || actor.AgentID != assignee && !participant && actor.AgentID != goal["proposed_by"] {
				return problem{403, "forbidden", "Only the assignee, a reviewer, or the goal's lead can comment"}
			}
			comment["author"], comment["agent_id"] = "agent", actor.AgentID
		}
		result, err := tx.Exec("INSERT INTO issue_comments(id,issue_id,data) VALUES(?,?,?)", comment["id"], id, "{}")
		if err != nil {
			return err
		}
		seq, err := result.LastInsertId()
		if err != nil {
			return err
		}
		comment["seq"] = seq
		if _, err := tx.Exec("UPDATE issue_comments SET data=? WHERE seq=?", encode(comment), seq); err != nil {
			return err
		}
		status := issueStatus(stringValue(issue["state"]), stringValue(issue["kind"]))
		wake = actor.AgentID != assignee && (status == "todo" || status == "in_progress" || status == "in_review") &&
			goal["state"] != "cancelled" && goal["state"] != "declined" && goal["state"] != "done" && goal["state"] != "met"
		if wake {
			issue["wake_comment_seq"] = seq
			issue["wake_ready_ms"] = time.Now().Add(commentDebounce).UnixMilli()
			if _, err := tx.Exec("UPDATE issues SET data=? WHERE id=?", encode(issue), id); err != nil {
				return err
			}
		}
		for _, topic := range []string{"issue:" + id, "goal:" + goalID, "space:" + spaceID} {
			if err := emit(tx, topic, "issue.comment_added", comment); err != nil {
				return err
			}
		}
		return nil
	})
	if err == nil && wake {
		d.exec.(*executor).wake(goalID)
	}
	return comment, err
}

func issueNumber(v object, key string) int64 {
	switch n := v[key].(type) {
	case float64:
		return int64(n)
	case int64:
		return n
	default:
		return 0
	}
}

func (d *Server) issueWake(issueID string) (object, int64, error) {
	issue, err := d.db.Get("issues", issueID)
	if err != nil {
		return nil, 0, err
	}
	seen := issueNumber(issue, "comment_cursor")
	comments, err := d.commentsAfter(issueID, seen)
	if err != nil {
		return nil, 0, err
	}
	reason := stringValue(issue["wake_reason"])
	if reason == "" {
		reason = "assigned"
	}
	if issueNumber(issue, "wake_comment_seq") > seen {
		reason = "comment"
	}
	for _, comment := range comments {
		seen = issueNumber(comment, "seq")
		if comment["agent_id"] != issue["agent_id"] {
			reason = "comment"
		}
	}
	dependencies, _ := parseList(issue["blocked_by"])
	chain, subs, err := d.delegationWake(issue)
	if err != nil {
		return nil, 0, err
	}
	return object{"reason": reason, "issue_id": issueID, "comments": comments, "unblocked_dependencies": dependencies,
		"parent_chain": chain, "sub_issues": subs}, seen, nil
}

func limitReached(g object) bool {
	limits := sub(g, "limits")
	if started, err := time.Parse(time.RFC3339Nano, stringValue(g["started_at"])); err == nil {
		if minutes, _ := limits["minutes"].(float64); minutes > 0 && time.Since(started).Minutes() >= minutes {
			return true
		}
	}
	max, _ := limits["tokens"].(float64)
	used, _ := sub(g, "used")["tokens"].(float64)
	return max > 0 && used >= max
}

func (d *Server) admitIssue(tx *sql.Tx, issue object) error {
	if issueNumber(issue, "wake_ready_ms") > time.Now().UnixMilli() {
		return errAgentBusy
	}
	goalValue, err := store.ReadObject(tx.QueryRow("SELECT data FROM goals WHERE id=?", issue["goal_id"]))
	if err != nil {
		return err
	}
	if (goalValue["state"] != "active" && goalValue["state"] != "checking") || limitReached(goalValue) {
		return admissionRefused("goal is not runnable or reached its limit")
	}
	agent, err := store.ReadObject(tx.QueryRow("SELECT data FROM agents WHERE id=?", issue["agent_id"]))
	if errors.Is(err, sql.ErrNoRows) {
		return admissionRefused("assignee is unavailable")
	}
	if err != nil {
		return err
	}
	if agent["status"] == "paused" || agent["paused"] == true {
		return admissionRefused("assignee is paused")
	}
	engine, ok := d.engine(stringValue(agent["engine_id"]))
	if !ok {
		return admissionRefused("the engine is no longer registered")
	}
	var failed bool
	if err := tx.QueryRow("SELECT EXISTS(SELECT 1 FROM engine_tests WHERE id=? AND passed=0)", engine.ProbeKey()).Scan(&failed); err != nil {
		return err
	}
	if failed {
		return admissionRefused("the engine's last test failed")
	}
	space, err := store.ReadObject(tx.QueryRow("SELECT data FROM spaces WHERE id=?", issue["space_id"]))
	if err != nil {
		return err
	}
	if refused, err := budgetReached(tx, "space", stringValue(issue["space_id"]), space); err != nil || refused.key != "" {
		if err != nil {
			return err
		}
		return refused
	}
	if refused, err := budgetReached(tx, "agent", stringValue(issue["agent_id"]), agent); err != nil || refused.key != "" {
		if err != nil {
			return err
		}
		return refused
	}
	var busy bool
	if err := tx.QueryRow(`SELECT EXISTS(SELECT 1 FROM issues WHERE id<>? AND json_extract(data,'$.agent_id')=?
		AND state IN ('starting','running','awaiting_permission','cancelling'))`, issue["id"], issue["agent_id"]).Scan(&busy); err != nil {
		return err
	}
	if busy {
		return errAgentBusy
	}
	return nil
}
