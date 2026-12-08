package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"slices"
	"strings"

	"factory/internal/goal"
	"factory/internal/mcp"
	"factory/internal/store"
)

const proposeSchema = `{"type":"object","required":["title","checks","issues"],"properties":{"title":{"type":"string"},` +
	`"checks":{"type":"array","items":{"type":"object","required":["kind"],"properties":{"kind":{"enum":["command","http","review"]},"spec":{"type":"object","description":"command: {run (required), timeout_s, source}; http: {url (required), method, expect_status}; review: {agent}"}}}},` +
	`"issues":{"type":"array","items":{"type":"object","required":["key","agent","title"],"properties":{"key":{"type":"string"},"agent":{"type":"string"},` +
	`"kind":{"enum":["edit","review","read"]},"source":{"type":"string"},"title":{"type":"string"},"brief":{"type":"string"},"blocked_by":{"type":"array","items":{"type":"string"}}}}},` +
	`"limits":{"type":"object","properties":{"minutes":{"type":"integer"},"tokens":{"type":"integer"}}}}}`

func (d *Server) initGoals() {
	d.mcp.Handle("goal_propose", "Propose a goal: issues, checks and limits. The user starts it.", proposeSchema, d.proposeGoal)
	d.registerCardAnswerer(d.startByText)
}

func (d *Server) registerGoals(handle func(pattern string, auth bool, next endpoint)) {
	handle("GET /spaces/{space_id}/goals", true, d.listGoals)
	handle("GET /goals/{goal_id}", true, d.getGoal)
	handle("PATCH /goals/{goal_id}", true, d.patchGoal)
	handle("POST /goals/{goal_id}/start", true, d.startGoal)
	handle("POST /goals/{goal_id}/decline", true, d.declineGoal)
	handle("POST /goals/{goal_id}/cancel", true, d.cancelGoal)
}

func (d *Server) planEnv(spaceID string) (goal.Env, error) {
	space, err := d.db.Get("spaces", spaceID)
	if err != nil {
		return goal.Env{}, err
	}
	agents, err := d.db.List("agents", "")
	if err != nil {
		return goal.Env{}, err
	}
	sources, err := d.db.List("sources", spaceID)
	if err != nil {
		return goal.Env{}, err
	}
	env := goal.Env{Agents: map[string]goal.AgentInfo{}, Repos: map[string]string{}}
	for _, a := range agents {
		env.Agents[stringValue(a["name"])] = goal.AgentInfo{ID: stringValue(a["id"]), Allowed: agentAllowed(space, a), MCP: a["engine_id"] != "eng_pi"}
	}
	for _, s := range sources {
		if s["kind"] == "repo" {
			env.Repos[stringValue(s["name"])] = stringValue(s["id"])
		}
	}
	return env, nil
}

func savePlan(tx *sql.Tx, goalID, spaceID string, p goal.Plan, env goal.Env) error {
	for _, j := range p.Issues {
		var source any
		if id := env.Repos[j.Source]; id != "" {
			source = id
		}
		needs := j.Needs
		if needs == nil {
			needs = []string{}
		}
		id := newID("iss")
		value := object{"id": id, "goal_id": goalID, "space_id": spaceID, "key": j.Key, "agent_id": env.Agents[j.Agent].ID, "kind": j.Kind,
			"title": j.Title, "brief": j.Brief, "blocked_by": needs, "source_id": source, "worktree_id": nil, "state": goal.IssuePending,
			"reason": nil, "attempt": 0, "report": nil, "review_notes": []object{}}
		if _, err := tx.Exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,?,?)", id, goalID, goal.IssuePending, encode(value)); err != nil {
			return err
		}
	}
	for _, c := range p.Checks {
		id, spec := newID("chk"), c.Spec
		if spec == nil {
			spec = map[string]any{}
		}
		value := object{"id": id, "goal_id": goalID, "kind": c.Kind, "spec": spec, "state": "pending", "candidate_sha": nil, "evidence": ""}
		if _, err := tx.Exec("INSERT INTO checks(id,parent,state,data) VALUES(?,?,?,?)", id, goalID, "pending", encode(value)); err != nil {
			return err
		}
	}
	return nil
}

func (d *Server) children(table, goalID string) ([]object, error) {
	rows, err := d.db.Query("SELECT data FROM "+table+" WHERE parent=? ORDER BY rowid", goalID)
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

func (d *Server) goalView(id string) (object, error) {
	g, err := d.db.Get("goals", id)
	if err != nil {
		return nil, err
	}
	issues, err := d.children("issues", id)
	if err != nil {
		return nil, err
	}
	for _, issue := range issues {
		publicIssue(issue)
	}
	g["issues"] = issues
	g["checks"], err = d.children("checks", id)
	return g, err
}

func (d *Server) proposeGoal(_ context.Context, s mcp.Session, args json.RawMessage) (any, error) {
	if !s.CanLead {
		return nil, &mcp.ToolError{Code: "forbidden", Message: "only a lead agent can propose goals"}
	}
	var plan goal.Plan
	if err := json.Unmarshal(args, &plan); err != nil {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "invalid goal_propose input"}
	}
	env, err := d.planEnv(s.SpaceID)
	if err == nil {
		err = goal.ValidatePlan(&plan, env)
	}
	var pe *goal.PlanError
	if errors.As(err, &pe) {
		return nil, &mcp.ToolError{Code: pe.Code, Message: pe.Reason}
	}
	if err != nil {
		return nil, err
	}
	id := newID("gol")
	g := object{"id": id, "space_id": s.SpaceID, "session_id": s.SessionID, "title": plan.Title, "state": goal.Proposed, "proposed_by": s.AgentID,
		"limits": plan.Limits, "used": object{"minutes": 0, "tokens": 0}, "progress": 0, "outcome": nil, "candidate": nil, "fix_rounds": 0,
		"started_at": nil, "closed_at": nil, "created_at": timestamp()}
	if s.Origin != "" {
		g["origin"] = object{"agent_chat_message_id": s.Origin}
	}
	err = d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("INSERT INTO goals(id,parent,state,data) VALUES(?,?,?,?)", id, s.SpaceID, goal.Proposed, encode(g)); err != nil {
			return err
		}
		if err := savePlan(tx, id, s.SpaceID, plan, env); err != nil {
			return err
		}
		card := newMessage(s.SessionID, object{"kind": "system"}, object{"type": "card", "card": "goal_proposal", "ref": id})
		if err := addMessage(tx, card); err != nil {
			return err
		}
		for _, topic := range []string{"session:" + s.SessionID, "space:" + s.SpaceID, "goal:" + id} {
			if err := emit(tx, topic, "goal.proposed", g); err != nil {
				return err
			}
		}
		return nil
	})
	if err != nil {
		return nil, err
	}
	d.recordActivity(s.SpaceID, "agent:"+s.AgentID, "goal.proposed", "goal", id, object{"title": plan.Title})
	return object{"goal_id": id, "state": goal.Proposed}, nil
}

func (d *Server) listGoals(w http.ResponseWriter, r *http.Request, _ string) error {
	space := r.PathValue("space_id")
	if _, err := d.db.Get("spaces", space); err != nil {
		return err
	}
	all, err := d.db.List("goals", space)
	if err != nil {
		return err
	}
	states := r.URL.Query()["state"]
	items := []object{}
	for _, g := range all {
		if len(states) > 0 && !slices.Contains(states, stringValue(g["state"])) {
			continue
		}
		v, err := d.goalView(stringValue(g["id"]))
		if err != nil {
			return err
		}
		items = append(items, v)
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) getGoal(w http.ResponseWriter, r *http.Request, _ string) error {
	v, err := d.goalView(r.PathValue("goal_id"))
	if err != nil {
		return err
	}
	w.Header().Set("ETag", etag(v))
	reply(w, 200, v)
	return nil
}

func (d *Server) patchGoal(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	v, err := d.goalView(r.PathValue("goal_id"))
	if err != nil {
		return err
	}
	if r.Header.Get("If-Match") != etag(v) {
		return problem{412, "precondition_failed", "Read the current ETag before updating"}
	}
	if v["state"] != string(goal.Proposed) {
		return conflict("Only a proposed goal can be edited")
	}
	spaceID, id := stringValue(v["space_id"]), stringValue(v["id"])
	env, err := d.planEnv(spaceID)
	if err != nil {
		return err
	}
	if input["limits"] == nil {
		input["limits"] = v["limits"]
	}
	// REST issues name agent_id/source_id; plans name agents and repos.
	issues, _ := input["issues"].([]any)
	for _, raw := range issues {
		j, _ := raw.(map[string]any)
		for name, a := range env.Agents {
			if a.ID == stringValue(j["agent_id"]) {
				j["agent"] = name
			}
		}
		for name, sourceID := range env.Repos {
			if sourceID == stringValue(j["source_id"]) {
				j["source"] = name
			}
		}
	}
	var plan goal.Plan
	if err := json.Unmarshal([]byte(encode(input)), &plan); err != nil {
		return bad("Expected a goal plan")
	}
	if err := goal.ValidatePlan(&plan, env); err != nil {
		var pe *goal.PlanError
		if errors.As(err, &pe) {
			return problem{422, pe.Code, pe.Reason}
		}
		return err
	}
	err = d.transaction(func(tx *sql.Tx) error {
		for _, table := range []string{"issues", "checks"} {
			if _, err := tx.Exec("DELETE FROM "+table+" WHERE parent=?", id); err != nil {
				return err
			}
		}
		if err := savePlan(tx, id, spaceID, plan, env); err != nil {
			return err
		}
		_, err := tx.Exec("UPDATE goals SET data=json_set(data,'$.title',?,'$.limits',json(?)) WHERE id=? AND state='proposed'", plan.Title, encode(plan.Limits), id)
		return err
	})
	if err != nil {
		return err
	}
	if v, err = d.goalView(id); err != nil {
		return err
	}
	w.Header().Set("ETag", etag(v))
	reply(w, 200, v)
	return nil
}

func (d *Server) activate(id string) error {
	_, err := d.moveGoal(id, goal.Proposed, goal.Active, func(v object) { v["started_at"] = timestamp() }, "you")
	return err
}

func (d *Server) startGoal(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("goal_id")
	if _, err := d.db.Get("goals", id); err != nil {
		return err
	}
	if err := d.activate(id); err != nil {
		return err
	}
	if err := d.exec.Start(d.ctx, id); err != nil {
		return err
	}
	return d.replyGoal(w, 202, id)
}

func (d *Server) declineGoal(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("goal_id")
	if _, err := d.db.Get("goals", id); err != nil {
		return err
	}
	if _, err := d.moveGoal(id, goal.Proposed, goal.Declined, func(v object) { v["closed_at"] = timestamp() }, "you"); err != nil {
		return err
	}
	return d.replyGoal(w, 200, id)
}

func (d *Server) cancelGoal(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("goal_id")
	g, err := d.db.Get("goals", id)
	if err != nil {
		return err
	}
	if _, err := d.moveGoal(id, goal.GoalState(stringValue(g["state"])), goal.Cancelled, func(v object) { v["closed_at"] = timestamp() }, "you"); err != nil {
		return err
	}
	if err := d.exec.Cancel(d.ctx, id); err != nil {
		return err
	}
	return d.replyGoal(w, 202, id)
}

func (d *Server) replyGoal(w http.ResponseWriter, status int, id string) error {
	v, err := d.goalView(id)
	if err == nil {
		reply(w, status, v)
	}
	return err
}

// startByText runs with d.mu held: it answers "go" or "start" when the session has exactly one proposed goal.
func (d *Server) startByText(session, text, _ string) (string, bool, error) {
	if word := strings.ToLower(strings.Trim(strings.TrimSpace(text), ".!")); word != "go" && word != "start" {
		return "", false, nil
	}
	rows, err := d.db.Query("SELECT id FROM goals WHERE state='proposed' AND json_extract(data,'$.session_id')=?", session)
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
	if len(open) != 1 {
		return "", false, nil
	}
	if err := d.activate(open[0]); err != nil {
		return "", false, err
	}
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		if err := d.exec.Start(d.ctx, open[0]); err != nil {
			d.log.Error("goal start failed", "goal", open[0], "error", err)
		}
	}()
	return open[0], true, nil
}
