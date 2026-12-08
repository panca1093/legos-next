package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"maps"
	"math"
	"net/http"
	"slices"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"factory/internal/goal"
)

// Runs: an issue agent turn is a row of `runs` (created on queue, patched here); a session or agent-chat turn
// is a row of `turn_runs`. The all_runs view joins both, so every query below reads one shape.
type telemetryState struct {
	mu      sync.Mutex
	last    time.Time
	pending bool
}

const (
	tickEvery  = 5 * time.Second
	runRetain  = 90 * 24 * time.Hour
	sqlTokens  = `CASE WHEN json_type(data,'$.usage')<>'object' THEN 0 WHEN coalesce(json_extract(data,'$.usage.totalTokens'),0)>0 THEN json_extract(data,'$.usage.totalTokens') ELSE coalesce(json_extract(data,'$.usage.inputTokens'),0)+coalesce(json_extract(data,'$.usage.outputTokens'),0) END`
	timeLayout = "2006-01-02T15:04:05.000Z"
)

func (d *Server) initTelemetry() { d.telemetry = &telemetryState{} }

func (d *Server) registerTelemetry(handle func(string, bool, endpoint)) {
	handle("GET /goals/{goal_id}/cost", true, d.goalCost)
	handle("GET /goals/{goal_id}/timeline", true, d.goalTimeline)
	handle("GET /spans", true, d.listSpans)
	handle("GET /agents/{agent_id}/stats", true, d.agentStats)
	handle("GET /activity", true, d.listActivity)
	handle("GET /runs", true, d.listRuns)
	handle("GET /runs/{run_id}", true, d.getRun)
	handle("GET /metrics/summary", true, d.metricsSummary)
	handle("GET /metrics/latency", true, d.metricsLatency)
	handle("GET /metrics/agents", true, d.metricsAgents)
}

func actorOf(actor []string) string {
	if len(actor) > 0 {
		return actor[0]
	}
	return "daemon"
}

func goalAction(to goal.GoalState, outcome any) string {
	if o, _ := outcome.(string); to == goal.Done && o != "" {
		return "goal." + o
	}
	return "goal.state_changed"
}

func spaceScope(table string, value object) string {
	if table == "spaces" {
		return stringValue(value["id"])
	}
	return ""
}

func (d *Server) permissionActivity(permission object, actor, action string, data object) {
	d.recordActivity("session:"+stringValue(permission["session_id"]), actor, action, "permission", stringValue(permission["id"]), data)
}

// recordActivity never blocks: spaceID may be "session:<id>" or "goal:<id>", resolved inside the writer
// transaction because callers can hold the only database connection.
func (d *Server) recordActivity(spaceID, actor, action, entity, entityID string, data object) {
	id, at := newID("act"), time.Now().UnixMilli()
	if data == nil {
		data = object{}
	}
	raw := encode(data)
	d.writer.Try(func(tx *sql.Tx) error {
		if table, key, ok := strings.Cut(spaceID, ":"); ok {
			spaceID = ""
			if table == "session" {
				_ = tx.QueryRow("SELECT parent FROM sessions WHERE id=?", key).Scan(&spaceID)
			} else {
				_ = tx.QueryRow("SELECT parent FROM goals WHERE id=?", key).Scan(&spaceID)
			}
		}
		_, err := tx.Exec("INSERT INTO activity(id,space_id,actor,action,entity,entity_id,at,data) VALUES(?,?,?,?,?,?,?,?)",
			id, spaceID, actor, action, entity, entityID, at, raw)
		return err
	})
	d.tick()
}

// tick emits metrics.tick on the node topic at most once per tickEvery; a burst collapses into one trailing tick.
func (d *Server) tick() {
	t := d.telemetry
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.pending {
		return
	}
	t.pending = true
	time.AfterFunc(max(0, tickEvery-time.Since(t.last)), func() {
		t.mu.Lock()
		t.pending, t.last = false, time.Now()
		t.mu.Unlock()
		if d.ctx.Err() != nil {
			return
		}
		data, err := d.tickData()
		if err == nil {
			err = d.transaction(func(tx *sql.Tx) error { return emit(tx, "node", "metrics.tick", data) })
		}
		if err != nil && d.ctx.Err() == nil {
			d.log.Error("metrics tick", "error", err)
		}
	})
}

func (d *Server) tickData() (object, error) {
	s, err := d.summary("")
	if err != nil {
		return nil, err
	}
	var active, needs int
	if err := d.db.QueryRow("SELECT count(*) FROM goals WHERE state IN ('active','checking')").Scan(&active); err != nil {
		return nil, err
	}
	if err := d.db.QueryRow("SELECT count(*) FROM permissions WHERE state='pending'").Scan(&needs); err != nil {
		return nil, err
	}
	return object{"active_goals": active, "needs": needs, "ttft_p95_ms": s["ttft_p95_ms"], "fanout_p95_ms": s["fanout_p95_ms"], "tokens_today": s["tokens_today"]}, nil
}

func queryLimit(r *http.Request) int {
	n, _ := strconv.Atoi(r.URL.Query().Get("limit"))
	if n <= 0 || n > 200 {
		return 50
	}
	return n
}

// filters builds " AND expr=?" clauses for each query parameter that is set; keys map parameter name to SQL expression.
func filters(r *http.Request, keys map[string]string) (string, []any) {
	var clause strings.Builder
	var args []any
	for _, name := range slices.Sorted(maps.Keys(keys)) {
		if v := r.URL.Query().Get(name); v != "" {
			clause.WriteString(" AND " + keys[name] + "=?")
			args = append(args, v)
		}
	}
	return clause.String(), args
}

func (d *Server) listActivity(w http.ResponseWriter, r *http.Request, _ string) error {
	after, _ := strconv.ParseInt(r.URL.Query().Get("after_seq"), 10, 64)
	where, args := filters(r, map[string]string{"space_id": "space_id", "actor": "actor", "entity": "entity", "entity_id": "entity_id"})
	rows, err := d.db.Query("SELECT seq,id,space_id,actor,action,entity,entity_id,at,data FROM activity WHERE seq>?"+where+" ORDER BY seq LIMIT ?",
		append(append([]any{after}, args...), queryLimit(r))...)
	if err != nil {
		return err
	}
	defer rows.Close()
	items, next := []object{}, after
	for rows.Next() {
		var seq, at int64
		var id, space, actor, action, entity, entityID, data string
		if err := rows.Scan(&seq, &id, &space, &actor, &action, &entity, &entityID, &at, &data); err != nil {
			return err
		}
		next = seq
		items = append(items, object{"seq": seq, "id": id, "space_id": space, "actor": actor, "action": action, "entity": entity,
			"entity_id": entityID, "at": time.UnixMilli(at).UTC().Format(timeLayout), "data": json.RawMessage(data)})
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items, "next_after_seq": next})
	return nil
}

func runView(run object) object {
	for _, key := range []string{"issue_id", "space_id", "wake_reason", "engine", "stop_reason", "cost", "ttft_ms", "permission_wait_ms", "skills", "stderr_tail", "elapsed_ms"} {
		if _, ok := run[key]; !ok {
			run[key] = nil
		}
	}
	if u, ok := run["usage"].(map[string]any); ok {
		in, _ := u["inputTokens"].(float64)
		out, _ := u["outputTokens"].(float64)
		run["usage"] = object{"input_tokens": in, "output_tokens": out, "total_tokens": usageTokens(u)}
	} else {
		run["usage"] = nil
	}
	return run
}

func (d *Server) listRuns(w http.ResponseWriter, r *http.Request, _ string) error {
	where, args := filters(r, map[string]string{"space_id": "json_extract(data,'$.space_id')", "agent_id": "json_extract(data,'$.agent_id')", "issue_id": "json_extract(data,'$.issue_id')"})
	rows, err := d.db.Query("SELECT data FROM all_runs WHERE 1=1"+where+" ORDER BY json_extract(data,'$.created_at') DESC, id LIMIT ?", append(args, queryLimit(r))...)
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		var raw string
		var run object
		if err := rows.Scan(&raw); err != nil {
			return err
		}
		if err := json.Unmarshal([]byte(raw), &run); err != nil {
			return err
		}
		items = append(items, runView(run))
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) getRun(w http.ResponseWriter, r *http.Request, _ string) error {
	var raw string
	var run object
	if err := d.db.QueryRow("SELECT data FROM all_runs WHERE id=?", r.PathValue("run_id")).Scan(&raw); err != nil {
		return err
	}
	if err := json.Unmarshal([]byte(raw), &run); err != nil {
		return err
	}
	reply(w, 200, runView(run))
	return nil
}

// turnStats times one agent turn: TTFT, permission waits and the engine's cumulative usage_update cost.
type turnStats struct {
	mu     sync.Mutex
	start  time.Time
	ttft   int64
	waited time.Duration
	cost   *float64
}

func newTurnStats() *turnStats { return &turnStats{start: time.Now(), ttft: -1} }

func (t *turnStats) observe(update object) {
	t.mu.Lock()
	defer t.mu.Unlock()
	switch update["sessionUpdate"] {
	case "agent_message_chunk":
		if content, _ := update["content"].(map[string]any); t.ttft < 0 && stringValue(content["text"]) != "" {
			t.ttft = time.Since(t.start).Milliseconds()
		}
	case "usage_update":
		if cost, _ := update["cost"].(map[string]any); cost != nil {
			if amount, ok := cost["amount"].(float64); ok {
				t.cost = &amount
			}
		}
	}
}

func (t *turnStats) timed(wait func() object) object {
	start := time.Now()
	defer func() {
		t.mu.Lock()
		t.waited += time.Since(start)
		t.mu.Unlock()
	}()
	return wait()
}

// fields returns the run columns; cost is this turn's share of the session's cumulative cost, and live remembers the total.
func (t *turnStats) fields(live *liveEngine, result json.RawMessage, err error) object {
	t.mu.Lock()
	defer t.mu.Unlock()
	reason := "error"
	var usage, cost, ttft any
	switch {
	case errors.Is(err, context.Canceled):
		reason = "cancelled"
	case err == nil:
		var outcome struct {
			Reason string         `json:"stopReason"`
			Usage  map[string]any `json:"usage"`
		}
		if json.Unmarshal(result, &outcome) == nil {
			reason = outcome.Reason
			if outcome.Usage != nil {
				usage = outcome.Usage
			}
		}
	}
	if t.cost != nil {
		delta := *t.cost - live.cost
		if delta < 0 {
			delta = *t.cost
		}
		live.cost, cost = *t.cost, math.Round(delta*1e9)/1e9
	}
	if t.ttft >= 0 {
		ttft = t.ttft
	}
	return object{"engine": live.engineID, "stop_reason": reason, "usage": usage, "cost": cost, "ttft_ms": ttft,
		"permission_wait_ms": t.waited.Milliseconds(), "skills": live.skills, "stderr_tail": live.peer.StderrTail(), "elapsed_ms": time.Since(t.start).Milliseconds()}
}

// endRun completes the runs row an issue turn was queued under.
func (d *Server) endRun(runID string, t *turnStats, live *liveEngine, g, wake object, result json.RawMessage, err error) {
	if runID == "" {
		return
	}
	run := t.fields(live, result, err)
	run["wake_reason"], run["session_id"], run["space_id"] = wake["reason"], g["session_id"], g["space_id"]
	patch := encode(run)
	d.writer.Try(func(tx *sql.Tx) error {
		_, err := tx.Exec("UPDATE runs SET data=json_patch(data,?) WHERE id=?", patch, runID)
		return err
	})
	d.tick()
}

// recordTurn writes the turn_runs row for a session or agent-chat turn.
func (d *Server) turnRow(t *turnStats, live *liveEngine, spaceID, sessionID, agentID, wake string, result json.RawMessage, err error) (id, raw string) {
	run := t.fields(live, result, err)
	id = newID("run")
	run["id"], run["session_id"], run["space_id"], run["agent_id"], run["wake_reason"], run["created_at"] = id, sessionID, spaceID, agentID, wake, timestamp()
	return id, encode(run)
}

// saveTurn stores the run row before returning its id, for callers that hand the id to a client.
func (d *Server) saveTurn(t *turnStats, live *liveEngine, spaceID, sessionID, agentID, wake string, result json.RawMessage, err error) (string, error) {
	id, raw := d.turnRow(t, live, spaceID, sessionID, agentID, wake, result, err)
	if _, err := d.db.Exec("INSERT INTO turn_runs(id,data) VALUES(?,?)", id, raw); err != nil {
		return "", err
	}
	d.tick()
	return id, nil
}

func (d *Server) recordTurn(t *turnStats, live *liveEngine, spaceID, sessionID, agentID, wake string, result json.RawMessage, err error) string {
	id, raw := d.turnRow(t, live, spaceID, sessionID, agentID, wake, result, err)
	d.writer.Try(func(tx *sql.Tx) error {
		_, err := tx.Exec("INSERT INTO turn_runs(id,data) VALUES(?,?)", id, raw)
		return err
	})
	d.tick()
	return id
}

func percentile(values []float64, p float64) any {
	if len(values) == 0 {
		return nil
	}
	sort.Float64s(values)
	return values[max(0, int(math.Ceil(p*float64(len(values))))-1)]
}

func (d *Server) floats(query string, args ...any) ([]float64, error) {
	rows, err := d.db.Query(query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []float64
	for rows.Next() {
		var v float64
		if err := rows.Scan(&v); err != nil {
			return nil, err
		}
		out = append(out, v)
	}
	return out, rows.Err()
}

func runWindow(space string) (string, []any) {
	where, args := " AND json_extract(data,'$.created_at')>=?", []any{time.Now().Add(-runRetain).UTC().Format(timeLayout)}
	if space != "" {
		where, args = where+" AND json_extract(data,'$.space_id')=?", append(args, space)
	}
	return where, args
}

func (d *Server) summary(space string) (object, error) {
	where, args := runWindow(space)
	metric := func(column string, positive bool) ([]float64, error) {
		extra := ""
		if positive {
			extra = " AND json_extract(data,'$." + column + "')>0"
		}
		return d.floats("SELECT json_extract(data,'$."+column+"') FROM all_runs WHERE json_extract(data,'$."+column+"') IS NOT NULL"+extra+where, args...)
	}
	ttft, err := metric("ttft_ms", false)
	if err != nil {
		return nil, err
	}
	waited, err := metric("permission_wait_ms", true)
	if err != nil {
		return nil, err
	}
	fanout, err := d.floats("SELECT duration_ms FROM spans WHERE name='fanout'")
	if err != nil {
		return nil, err
	}
	var cost float64
	var tokens, runs, today, goalsMet int64
	if err := d.db.QueryRow("SELECT coalesce(sum(json_extract(data,'$.cost')),0), coalesce(sum("+sqlTokens+"),0), count(*) FROM all_runs WHERE 1=1"+where, args...).Scan(&cost, &tokens, &runs); err != nil {
		return nil, err
	}
	now := time.Now()
	midnight := time.Date(now.Year(), now.Month(), now.Day(), 0, 0, 0, 0, now.Location()).UTC().Format(timeLayout)
	if err := d.db.QueryRow("SELECT coalesce(sum("+sqlTokens+"),0) FROM all_runs WHERE json_extract(data,'$.created_at')>=?", midnight).Scan(&today); err != nil {
		return nil, err
	}
	goalQuery, goalArgs := "SELECT count(*) FROM goals WHERE state IN ('met','done')", []any{}
	if space != "" {
		goalQuery, goalArgs = goalQuery+" AND parent=?", []any{space}
	}
	if err := d.db.QueryRow(goalQuery, goalArgs...).Scan(&goalsMet); err != nil {
		return nil, err
	}
	return object{"goals_met": goalsMet, "ttft_p95_ms": percentile(ttft, 0.95), "waited_p95_ms": percentile(waited, 0.95),
		"fanout_p95_ms": percentile(fanout, 0.95), "cost": cost, "tokens": tokens, "tokens_today": today, "runs": runs}, nil
}

func (d *Server) metricsSummary(w http.ResponseWriter, r *http.Request, _ string) error {
	s, err := d.summary(r.URL.Query().Get("space_id"))
	if err == nil {
		reply(w, 200, s)
	}
	return err
}

func (d *Server) metricsLatency(w http.ResponseWriter, r *http.Request, _ string) error {
	metric := map[string]string{"": "ttft_ms", "ttft": "ttft_ms", "turn": "elapsed_ms", "permission_wait": "permission_wait_ms"}[r.URL.Query().Get("metric")]
	if metric == "" {
		return bad("metric must be ttft, turn or permission_wait")
	}
	where, args := runWindow(r.URL.Query().Get("space_id"))
	extra, more := filters(r, map[string]string{"agent_id": "json_extract(data,'$.agent_id')", "engine": "json_extract(data,'$.engine')"})
	rows, err := d.db.Query("SELECT coalesce(json_extract(data,'$.agent_id'),''), coalesce(json_extract(data,'$.engine'),''), json_extract(data,'$.created_at'), json_extract(data,'$."+metric+"') FROM all_runs WHERE json_extract(data,'$."+metric+"') IS NOT NULL"+where+extra+" ORDER BY json_extract(data,'$.created_at')",
		append(args, more...)...)
	if err != nil {
		return err
	}
	defer rows.Close()
	type series struct {
		agent, engine string
		points        []object
		values        []float64
	}
	groups, order := map[string]*series{}, []string{}
	for rows.Next() {
		var agent, engine, at string
		var v float64
		if err := rows.Scan(&agent, &engine, &at, &v); err != nil {
			return err
		}
		key := agent + "/" + engine
		if groups[key] == nil {
			groups[key] = &series{agent: agent, engine: engine}
			order = append(order, key)
		}
		groups[key].points, groups[key].values = append(groups[key].points, object{"at": at, "ms": v}), append(groups[key].values, v)
	}
	if err := rows.Err(); err != nil {
		return err
	}
	items := []object{}
	for _, key := range order {
		g := groups[key]
		items = append(items, object{"metric": strings.TrimSuffix(metric, "_ms"), "agent_id": g.agent, "engine": g.engine, "count": len(g.values),
			"p50_ms": percentile(slices.Clone(g.values), 0.5), "p95_ms": percentile(slices.Clone(g.values), 0.95), "points": g.points[max(0, len(g.points)-200):]})
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) metricsAgents(w http.ResponseWriter, r *http.Request, _ string) error {
	where, args := runWindow(r.URL.Query().Get("space_id"))
	rows, err := d.db.Query("SELECT coalesce(json_extract(data,'$.agent_id'),''), coalesce(json_extract(data,'$.elapsed_ms'),-1), coalesce(json_extract(data,'$.permission_wait_ms'),0), coalesce(json_extract(data,'$.stop_reason'),''), coalesce(json_extract(data,'$.state'),'') FROM all_runs WHERE 1=1"+where, args...)
	if err != nil {
		return err
	}
	defer rows.Close()
	type stats struct {
		runs, errors int
		waited       float64
		turns        []float64
	}
	byAgent := map[string]*stats{}
	for rows.Next() {
		var agent, stop, state string
		var elapsed, waited float64
		if err := rows.Scan(&agent, &elapsed, &waited, &stop, &state); err != nil {
			return err
		}
		s := byAgent[agent]
		if s == nil {
			s = &stats{}
			byAgent[agent] = s
		}
		s.runs++
		s.waited += waited
		if elapsed >= 0 {
			s.turns = append(s.turns, elapsed)
		}
		if state == "failed" || stop != "" && stop != "end_turn" && stop != "cancelled" {
			s.errors++
		}
	}
	if err := rows.Err(); err != nil {
		return err
	}
	rows.Close()
	issues := map[string]map[string]int{}
	counts, err := d.db.Query("SELECT coalesce(json_extract(data,'$.agent_id'),''), state, count(*) FROM issues GROUP BY 1,2")
	if err != nil {
		return err
	}
	defer counts.Close()
	for counts.Next() {
		var agent, state string
		var n int
		if err := counts.Scan(&agent, &state, &n); err != nil {
			return err
		}
		if issues[agent] == nil {
			issues[agent] = map[string]int{}
		}
		issues[agent][state] = n
	}
	counts.Close()
	agents, err := d.db.List("agents", "")
	if err != nil {
		return err
	}
	items := []object{}
	for _, a := range agents {
		id := stringValue(a["id"])
		s, c := byAgent[id], issues[id]
		if s == nil {
			s = &stats{}
		}
		var success any
		if done, failed := c["done"], c["failed"]; done+failed > 0 {
			success = float64(done) / float64(done+failed)
		}
		health := "ok"
		switch {
		case s.runs == 0:
			health = "idle"
		case float64(s.errors)/float64(s.runs) > 0.25:
			health = "degraded"
		}
		total := 0
		for _, n := range c {
			total += n
		}
		items = append(items, object{"agent_id": id, "name": a["name"], "issues": total, "success": success, "runs": s.runs, "turn_p95_ms": percentile(s.turns, 0.95),
			"waited_ms": s.waited, "errors": s.errors, "health": health})
	}
	reply(w, 200, object{"items": items})
	return nil
}
