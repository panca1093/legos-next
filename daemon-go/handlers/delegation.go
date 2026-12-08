package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"slices"
	"strings"

	"factory/internal/goal"
	"factory/internal/mcp"
)

func (x *executor) initDelegation() {
	x.d.mcp.Handle("issue_create", "Delegate: create a sub-issue under your own issue for another agent in this space. Your issue waits until it is done.",
		`{"type":"object","required":["title","assignee"],"properties":{"title":{"type":"string"},"brief":{"type":"string"},"assignee":{"type":"string"},"kind":{"enum":["edit","read"]}}}`,
		func(ctx context.Context, s mcp.Session, args json.RawMessage) (any, error) {
			id, err := x.createSubIssue(ctx, s, args)
			var p problem
			if errors.As(err, &p) {
				return nil, &mcp.ToolError{Code: p.code, Message: p.detail}
			}
			if err != nil {
				return nil, err
			}
			return object{"issue_id": id}, nil
		})
}

func (x *executor) createSubIssue(ctx context.Context, s mcp.Session, args json.RawMessage) (string, error) {
	d := x.d
	var in struct{ Title, Brief, Assignee, Kind string }
	if json.Unmarshal(args, &in) != nil || strings.TrimSpace(in.Title) == "" || in.Assignee == "" {
		return "", bad("title and assignee are required")
	}
	if in.Kind == "" {
		in.Kind = "read"
	}
	if in.Kind != "edit" && in.Kind != "read" {
		return "", bad("kind must be edit or read")
	}
	if s.IssueID == "" {
		return "", problem{403, "forbidden", "issue_create is only available inside an issue"}
	}
	issue, err := d.db.Get("issues", s.IssueID)
	if err != nil {
		return "", err
	}
	g, err := d.db.Get("goals", stringValue(issue["goal_id"]))
	if err != nil {
		return "", err
	}
	switch {
	case issue["state"] != "running" && issue["state"] != "awaiting_permission":
		return "", conflict("The issue is not running")
	case g["state"] != "active" || limitReached(g):
		return "", problem{409, "limit_reached", "The goal is not active or reached its limit"}
	case issue["parent_id"] != nil:
		return "", problem{422, "depth_exceeded", "A sub-issue cannot delegate further (depth <= 2)"}
	}
	caller, err := d.db.Get("agents", s.AgentID)
	if err != nil {
		return "", err
	}
	allowed, set := caller["can_delegate"].(bool)
	if !set {
		allowed = caller["id"] == g["proposed_by"]
	}
	if !allowed {
		return "", problem{403, "forbidden", "This agent cannot delegate"}
	}
	space, err := d.db.Get("spaces", stringValue(g["space_id"]))
	if err != nil {
		return "", err
	}
	agents, err := d.db.List("agents", "")
	if err != nil {
		return "", err
	}
	i := slices.IndexFunc(agents, func(a object) bool {
		return a["id"] == in.Assignee || strings.EqualFold(stringValue(a["name"]), in.Assignee)
	})
	if i < 0 || !agentAllowed(space, agents[i]) {
		return "", problem{422, "outside_space", "The assignee is not an agent of this space"}
	}
	if agents[i]["id"] == s.AgentID {
		return "", problem{422, "self_assign", "You cannot assign a sub-issue to yourself"}
	}
	if v, ok := agents[i]["can_receive"].(bool); ok && !v {
		return "", problem{403, "forbidden", "The assignee does not accept delegated issues"}
	}
	id, err := x.AddIssue(ctx, stringValue(g["id"]), goal.IssueSpec{Agent: stringValue(agents[i]["id"]), Kind: in.Kind, Title: in.Title, Brief: in.Brief,
		Source: stringValue(issue["source_id"]), Parent: s.IssueID})
	if err != nil {
		return "", err
	}
	return id, d.transaction(func(tx *sql.Tx) error {
		return patch(tx, "issues", s.IssueID, func(v object) error {
			needs, _ := parseList(v["blocked_by"])
			v["blocked_by"] = append(needs, id)
			return nil
		})
	})
}

// waitingOnSubIssues reports whether a turn ended while delegated sub-issues are still open.
func waitingOnSubIssues(issue object, all []object) bool {
	needs, _ := parseList(issue["blocked_by"])
	return slices.ContainsFunc(all, func(j object) bool {
		return j["parent_id"] == issue["id"] && slices.Contains(needs, stringValue(j["key"])) && j["state"] != "done"
	})
}

// delegationWake is the wake block's view of where the issue sits: the chain up to the goal and its sub-issues.
func (d *Server) delegationWake(issue object) (chain, subs []object, err error) {
	g, err := d.db.Get("goals", stringValue(issue["goal_id"]))
	if err != nil {
		return nil, nil, err
	}
	all, err := d.db.List("issues", stringValue(issue["goal_id"]))
	if err != nil {
		return nil, nil, err
	}
	chain = []object{{"type": "goal", "id": g["id"], "title": g["title"]}}
	if i := slices.IndexFunc(all, func(j object) bool { return j["id"] == issue["parent_id"] }); i >= 0 {
		chain = append(chain, object{"type": "issue", "id": all[i]["id"], "title": all[i]["title"]})
	}
	chain = append(chain, object{"type": "issue", "id": issue["id"], "title": issue["title"]})
	subs = []object{}
	for _, j := range all {
		if j["parent_id"] == issue["id"] {
			subs = append(subs, object{"id": j["id"], "title": j["title"], "agent_id": j["agent_id"],
				"status": issueStatus(stringValue(j["state"]), stringValue(j["kind"])), "summary": sub(j, "report")["summary"]})
		}
	}
	return chain, subs, nil
}

// escalate handles a sub-issue that reported blocked and reports whether the lead owns it now (the goal must not block yet).
// The lead gets one escalation issue; if it ends blocked or failed it is the only issue that blocks the goal, so the user sees one question.
func (x *executor) escalate(g, j object, all []object) bool {
	d := x.d
	if j["state"] != "blocked" || j["parent_id"] == nil || sub(j, "report")["status"] != "blocked" {
		return false
	}
	if esc := stringValue(j["escalation"]); esc != "" {
		i := slices.IndexFunc(all, func(e object) bool { return e["id"] == esc })
		if i < 0 {
			return false
		}
		switch e := all[i]; e["state"] {
		case "done":
			if _, err := d.moveIssue(stringValue(j["id"]), goal.IssueBlocked, goal.IssueQueued, func(v object) {
				v["attempt"] = v["attempt"].(float64) + 1
				v["reason"], v["report"], v["wake_reason"], v["escalation"] = nil, nil, "answered", nil
				v["brief"] = stringValue(v["brief"]) + "\n\nLead: " + stringValue(sub(e, "report")["summary"])
			}, "agent:"+stringValue(e["agent_id"])); err != nil {
				return false
			}
			x.wake(stringValue(g["id"]))
			return true
		case "cancelled":
			return false
		}
		return true
	}
	lead := stringValue(g["proposed_by"])
	space, serr := d.db.Get("spaces", stringValue(g["space_id"]))
	agent, aerr := d.db.Get("agents", lead)
	if j["escalated"] == true || lead == "" || lead == j["agent_id"] || serr != nil || aerr != nil || !agentAllowed(space, agent) || agent["can_receive"] == false {
		return false
	}
	id, err := x.AddIssue(d.ctx, stringValue(g["id"]), goal.IssueSpec{Agent: lead, Kind: "read", Wake: "escalated", Escalates: stringValue(j["id"]),
		Title: "Escalation: " + stringValue(j["title"]),
		Brief: "Sub-issue \"" + stringValue(j["title"]) + "\" is blocked: " + stringValue(j["reason"]) + "\n\nIf you can resolve it, report done with the answer or instruction in the summary and the sub-issue restarts with it. " +
			"If only the user can, report blocked with the question to ask."})
	if err != nil {
		d.log.Error("escalate", "issue", j["id"], "error", err)
		return false
	}
	if _, err := d.db.Exec("UPDATE issues SET data=json_set(data,'$.escalation',?,'$.escalated',json('true')) WHERE id=?", id, j["id"]); err != nil {
		d.log.Error("escalate", "issue", j["id"], "error", err)
	}
	return true
}
