package handlers

import (
	"database/sql"
	"encoding/json"
	"fmt"

	"factory/internal/goal"
)

// Persist rule (docs/04-skeleton.md §3.3): the guarded state UPDATE and its event commit in one transaction.
func (d *Server) moveGoal(id string, from, to goal.GoalState, mutate func(object), actor ...string) (object, error) {
	g, err := d.move("goals", id, string(from), string(to), goal.CheckGoal(from, to), mutate, func(tx *sql.Tx, v object) error {
		change := object{"goal_id": id, "from": from, "to": to}
		for _, key := range []string{"outcome"} {
			if v[key] != nil {
				change[key] = v[key]
			}
		}
		if err := emit(tx, "goal:"+id, "goal.state_changed", change); err != nil {
			return err
		}
		if err := emit(tx, "space:"+stringValue(v["space_id"]), "goal.state_changed", change); err != nil {
			return err
		}
		return emit(tx, "session:"+stringValue(v["session_id"]), "goal.state_changed", change)
	})
	if err == nil {
		d.recordActivity(stringValue(g["space_id"]), actorOf(actor), goalAction(to, g["outcome"]), "goal", id, object{"from": from, "to": to, "outcome": g["outcome"]})
		if to == goal.Done || to == goal.Cancelled {
			d.settleMemory(id, to == goal.Done)
		}
	}
	return g, err
}

func issueStatus(state, kind string) string {
	switch goal.IssueState(state) {
	case goal.IssuePending, goal.IssueQueued:
		return "todo"
	case goal.IssueStarting, goal.IssueRunning, goal.IssueAwaitingPermission, goal.IssueCancelling:
		if kind == "review" {
			return "in_review"
		}
		return "in_progress"
	case goal.IssueFailed:
		return "blocked"
	default:
		return state
	}
}

func publicIssue(issue object) object {
	if issue != nil {
		issue["status"] = issueStatus(stringValue(issue["state"]), stringValue(issue["kind"]))
		delete(issue, "state")
	}
	return issue
}

func runState(state goal.IssueState) string {
	switch state {
	case goal.IssueDone, goal.IssueBlocked, goal.IssuePending:
		return "ended"
	default:
		return string(state)
	}
}

func (d *Server) moveIssue(id string, from, to goal.IssueState, mutate func(object), actor ...string) (object, error) {
	return d.moveIssueWithAnswer(id, from, to, mutate, "", actor...)
}

func (d *Server) moveIssueWithAnswer(id string, from, to goal.IssueState, mutate func(object), answer string, actor ...string) (object, error) {
	issue, err := d.move("issues", id, string(from), string(to), goal.CheckIssue(from, to), func(v object) {
		if mutate != nil {
			mutate(v)
		}
		if to == goal.IssueQueued || from == goal.IssueQueued && v["run_id"] == nil {
			v["run_id"] = newID("run")
		}
	}, func(tx *sql.Tx, v object) error {
		goalTopic, spaceTopic := "goal:"+stringValue(v["goal_id"]), "space:"+stringValue(v["space_id"])
		issueTopic := "issue:" + id
		if to == goal.IssueQueued && answer != "" {
			if err := resolveQuestion(tx, "issue", id, "answered", answer); err != nil {
				return err
			}
		} else if to == goal.IssueQueued || to == goal.IssueCancelled || to == goal.IssueDone || to == goal.IssueFailed {
			if err := resolveQuestion(tx, "issue", id, "closed", ""); err != nil {
				return err
			}
		}
		if to == goal.IssueStarting {
			if err := d.admitIssue(tx, v); err != nil {
				return err
			}
		}
		if from == goal.IssueRunning && to == goal.IssueDone && issueNumber(v, "wake_comment_seq") > issueNumber(v, "comment_cursor") {
			return errPendingComment
		}
		if runID := stringValue(v["run_id"]); runID != "" {
			state := runState(to)
			if from == goal.IssueQueued && to == goal.IssueBlocked {
				state = "refused"
			}
			if to == goal.IssueQueued || from == goal.IssueQueued {
				run := object{"id": runID, "issue_id": id, "agent_id": v["agent_id"], "space_id": v["space_id"], "state": state, "created_at": timestamp()}
				if _, err := tx.Exec(`INSERT INTO runs(id,parent,state,data) VALUES(?,?,?,?)
				    ON CONFLICT(id) DO UPDATE SET state=excluded.state,data=json_set(runs.data,'$.state',excluded.state)`, runID, id, state, encode(run)); err != nil {
					return err
				}
			} else {
				if _, err := tx.Exec("UPDATE runs SET state=?,data=json_set(data,'$.state',?) WHERE id=?", state, state, runID); err != nil {
					return err
				}
			}
			change := object{"run_id": runID, "issue_id": id, "from": runState(from), "to": state}
			for _, topic := range []string{issueTopic, goalTopic, spaceTopic} {
				if err := emit(tx, topic, "run.state_changed", change); err != nil {
					return err
				}
			}
		}
		fromStatus, toStatus := issueStatus(string(from), stringValue(v["kind"])), issueStatus(string(to), stringValue(v["kind"]))
		if fromStatus == toStatus {
			return nil
		}
		change := object{"issue_id": id, "from": fromStatus, "to": toStatus, "attempt": v["attempt"]}
		for _, topic := range []string{issueTopic, goalTopic, spaceTopic} {
			if err := emit(tx, topic, "issue.state_changed", change); err != nil {
				return err
			}
		}
		return nil
	})
	if err == nil {
		fromStatus, toStatus := issueStatus(string(from), stringValue(issue["kind"])), issueStatus(string(to), stringValue(issue["kind"]))
		if fromStatus != toStatus {
			d.recordActivity(stringValue(issue["space_id"]), actorOf(actor), "issue.state_changed", "issue", id, object{"from": fromStatus, "to": toStatus, "goal_id": issue["goal_id"]})
		}
	}
	return issue, err
}

func (d *Server) move(table, id, from, to string, allowed error, mutate func(object), publish func(*sql.Tx, object) error) (object, error) {
	if allowed != nil {
		return nil, conflict(allowed.Error())
	}
	var value object
	err := d.transaction(func(tx *sql.Tx) error {
		var raw string
		if err := tx.QueryRow("SELECT data FROM "+table+" WHERE id=? AND state=?", id, from).Scan(&raw); err != nil {
			if err == sql.ErrNoRows {
				return conflict(fmt.Sprintf("%s %s is not %s", table, id, from))
			}
			return err
		}
		if err := json.Unmarshal([]byte(raw), &value); err != nil {
			return err
		}
		value["state"] = to
		if mutate != nil {
			mutate(value)
		}
		if _, err := tx.Exec("UPDATE "+table+" SET state=?,data=? WHERE id=?", to, encode(value), id); err != nil {
			return err
		}
		return publish(tx, value)
	})
	return value, err
}
