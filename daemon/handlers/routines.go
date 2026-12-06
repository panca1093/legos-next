package handlers

import (
	"net/http"
	"strconv"
	"strings"
	"time"

	"factory/internal/goal"
)

const routineTick = 15 * time.Second

type cronSpec struct {
	min, hour, dom, mon, dow uint64
	domStar, dowStar         bool
}

func parseCron(s string) (c cronSpec, err error) {
	f := strings.Fields(s)
	if len(f) != 5 {
		return c, bad("cron must have 5 fields: minute hour day-of-month month day-of-week")
	}
	var star [5]bool
	for i, p := range []struct {
		dst    *uint64
		lo, hi int
	}{{&c.min, 0, 59}, {&c.hour, 0, 23}, {&c.dom, 1, 31}, {&c.mon, 1, 12}, {&c.dow, 0, 7}} {
		if *p.dst, star[i], err = parseCronField(f[i], p.lo, p.hi); err != nil {
			return c, bad("invalid cron field " + strconv.Quote(f[i]))
		}
	}
	if c.dow&(1<<7) != 0 {
		c.dow |= 1
	}
	c.domStar, c.dowStar = star[2], star[4]
	return c, nil
}

func parseCronField(field string, lo, hi int) (mask uint64, star bool, err error) {
	for _, part := range strings.Split(field, ",") {
		span, step, hasStep := strings.Cut(part, "/")
		n := 1
		if hasStep {
			if n, err = strconv.Atoi(step); err != nil || n < 1 {
				return 0, false, strconv.ErrSyntax
			}
		}
		a, b := lo, hi
		if span == "*" {
			star = star || !hasStep
		} else {
			from, to, isRange := strings.Cut(span, "-")
			if a, err = strconv.Atoi(from); err != nil {
				return 0, false, err
			}
			switch {
			case isRange:
				b, err = strconv.Atoi(to)
			case !hasStep:
				b = a
			}
			if err != nil {
				return 0, false, err
			}
		}
		if a < lo || b > hi || a > b {
			return 0, false, strconv.ErrRange
		}
		for v := a; v <= b; v += n {
			mask |= 1 << v
			if n > b-v {
				break
			}
		}
	}
	return mask, star, nil
}

func (c cronSpec) matches(t time.Time) bool {
	dom, dow := c.dom&(1<<t.Day()) != 0, c.dow&(1<<int(t.Weekday())) != 0
	day := dom || dow
	if c.domStar || c.dowStar {
		day = dom && dow
	}
	return c.min&(1<<t.Minute()) != 0 && c.hour&(1<<t.Hour()) != 0 && c.mon&(1<<int(t.Month())) != 0 && day
}

func (d *Server) registerRoutines(handle func(pattern string, auth bool, next endpoint)) {
	handle("GET /spaces/{space_id}/routines", true, d.listRecords("routines", "space_id"))
	handle("POST /spaces/{space_id}/routines", true, d.createRoutine)
	handle("GET /routines/{routine_id}", true, d.getRecord("routines", "routine_id"))
	handle("PATCH /routines/{routine_id}", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		return d.patchRecord(w, r, "routines", r.PathValue("routine_id"), d.routineInput)
	})
	handle("DELETE /routines/{routine_id}", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		return d.changeRecords(w, "DELETE FROM routines WHERE id=?", r.PathValue("routine_id"))
	})
}

func (d *Server) routineInput(v object) (object, error) {
	title, brief := strings.TrimSpace(stringValue(v["title"])), stringValue(v["brief"])
	if title == "" || len(title) > 128 || len(brief) > 8000 {
		return nil, bad("title is required and title and brief must fit their size limits")
	}
	if _, err := parseCron(stringValue(v["cron"])); err != nil {
		return nil, err
	}
	agent, err := d.db.Get("agents", stringValue(v["agent_id"]))
	if err != nil {
		return nil, bad("agent_id must identify an existing agent")
	}
	space, err := d.db.Get("spaces", stringValue(v["space_id"]))
	if err != nil {
		return nil, err
	}
	if !agentAllowed(space, agent) {
		return nil, bad("agent_id must identify an agent allowed in this space")
	}
	if id := stringValue(v["session_id"]); id != "" {
		if _, err := d.db.Exec("UPDATE sessions SET data=json_set(data,'$.lead_agent_id',?,'$.participants',json(?)) WHERE id=?", v["agent_id"], encode([]string{stringValue(v["agent_id"])}), id); err != nil {
			return nil, err
		}
	}
	if _, ok := v["enabled"].(bool); !ok {
		v["enabled"] = true
	}
	v["title"] = title
	return v, nil
}

func (d *Server) createRoutine(w http.ResponseWriter, r *http.Request, _ string) error {
	spaceID := r.PathValue("space_id")
	space, err := d.db.Get("spaces", spaceID)
	if err != nil {
		return err
	}
	if space["archived_at"] != nil {
		return conflict("Space is archived")
	}
	input, err := body(w, r)
	if err != nil {
		return err
	}
	v := object{"id": newID("rtn"), "space_id": spaceID, "agent_id": input["agent_id"], "title": input["title"], "brief": input["brief"],
		"cron": input["cron"], "enabled": input["enabled"], "last_run_at": nil, "created_at": timestamp()}
	if v, err = d.routineInput(v); err != nil {
		return err
	}
	sessionID := newID("ses")
	v["session_id"] = sessionID
	session := object{"id": sessionID, "space_id": spaceID, "title": v["title"], "mode": "none", "lead_agent_id": v["agent_id"],
		"worktree_id": nil, "participants": []string{stringValue(v["agent_id"])}, "busy": false, "updated_at": timestamp()}
	if _, err := d.db.Insert("sessions", spaceID, session); err != nil {
		return err
	}
	if _, err := d.db.Insert("routines", spaceID, v); err != nil {
		return err
	}
	d.recordActivity(spaceID, "you", "routine.created", "routine", stringValue(v["id"]), object{"name": v["title"]})
	w.Header().Set("ETag", etag(v))
	reply(w, 201, v)
	return nil
}

// StartRoutines fires each due routine once per cron minute; a minute the daemon was down for is never replayed.
func (d *Server) StartRoutines() {
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		ticker := time.NewTicker(routineTick)
		defer ticker.Stop()
		for {
			select {
			case <-d.ctx.Done():
				return
			case now := <-ticker.C:
				if err := d.fireRoutines(now); err != nil {
					d.log.Warn("routines", "err", err)
				}
			}
		}
	}()
}

func (d *Server) fireRoutines(now time.Time) error {
	occurrence := time.Date(now.Year(), now.Month(), now.Day(), now.Hour(), now.Minute(), 0, 0, now.Location())
	routines, err := d.db.List("routines", "")
	if err != nil {
		return err
	}
	for _, rt := range routines {
		spec, err := parseCron(stringValue(rt["cron"]))
		if err != nil || rt["enabled"] != true || !spec.matches(occurrence) {
			continue
		}
		if err := d.fireRoutine(rt, occurrence.UTC().Format(time.RFC3339)); err != nil {
			d.log.Warn("routine", "id", rt["id"], "err", err)
		}
	}
	return nil
}

func (d *Server) fireRoutine(rt object, at string) error {
	spaceID := stringValue(rt["space_id"])
	space, err := d.db.Get("spaces", spaceID)
	if err != nil || space["archived_at"] != nil {
		return err
	}
	agent, err := d.db.Get("agents", stringValue(rt["agent_id"]))
	if err != nil {
		return err
	}
	if !agentAllowed(space, agent) {
		return nil
	}
	prev := rt["last_run_at"]
	res, err := d.db.Exec("UPDATE routines SET data=json_set(data,'$.last_run_at',?) WHERE id=? AND COALESCE(json_extract(data,'$.last_run_at'),'')<?", at, rt["id"], at)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n == 0 {
		return nil
	}
	id := newID("gol")
	g := object{"id": id, "space_id": spaceID, "session_id": rt["session_id"], "title": rt["title"], "state": goal.Active, "proposed_by": rt["agent_id"],
		"limits": object{}, "used": object{"minutes": 0, "tokens": 0}, "progress": 0, "outcome": nil, "candidate": nil, "fix_rounds": 0,
		"origin": object{"routine_id": rt["id"]}, "started_at": timestamp(), "closed_at": nil, "created_at": timestamp()}
	if _, err := d.db.Exec("INSERT INTO goals(id,parent,state,data) VALUES(?,?,?,?)", id, spaceID, goal.Active, encode(g)); err != nil {
		return err
	}
	if _, err = d.exec.AddIssue(d.ctx, id, goal.IssueSpec{Key: "run", Wake: "schedule", Agent: stringValue(rt["agent_id"]), Kind: "read", Title: stringValue(rt["title"]), Brief: stringValue(rt["brief"])}); err != nil {
		d.db.Exec("DELETE FROM goals WHERE id=?", id)
		d.db.Exec("UPDATE routines SET data=json_set(data,'$.last_run_at',?) WHERE id=?", prev, rt["id"])
		return err
	}
	d.recordActivity(spaceID, "daemon", "routine.fired", "routine", stringValue(rt["id"]), object{"goal_id": id})
	return err
}
