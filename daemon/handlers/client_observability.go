package handlers

import (
	"database/sql"
	"errors"
	"math"
	"net/http"
	"slices"
	"strconv"
	"strings"

	"time"

	"factory/internal/store"
)

type clientSpan struct {
	id, trace, issue, session, agent, name, status string
	start, duration                                int64
}

func (s clientSpan) view() object {
	var trace any
	if s.trace != "" {
		trace = s.trace
	}
	return object{"id": s.id, "trace_id": trace, "parent_id": nil, "name": s.name,
		"status": s.status, "start": time.UnixMilli(s.start).UTC().Format(timeLayout),
		"end": time.UnixMilli(s.start + s.duration).UTC().Format(timeLayout), "duration_ms": s.duration,
		"attrs": object{"session_id": s.session, "issue_id": s.issue, "agent_id": s.agent}}
}

func (d *Server) recordSpan(session, trace, issue, agent, name, status string, start time.Time) {
	span := clientSpan{newID("spn"), trace, issue, session, agent, name, status, start.UnixMilli(), time.Since(start).Milliseconds()}
	d.writer.Try(func(tx *sql.Tx) error {
		if span.trace == "" && span.issue != "" {
			err := tx.QueryRow("SELECT parent FROM issues WHERE id=?", span.issue).Scan(&span.trace)
			if err != nil && !errors.Is(err, sql.ErrNoRows) {
				return err
			}
		}
		if _, err := tx.Exec("INSERT INTO spans(id,session_id,agent_id,name,duration_ms) VALUES(?,?,?,?,?)",
			span.id, span.session, span.agent, span.name, span.duration); err != nil {
			return err
		}
		if _, err := tx.Exec("INSERT INTO span_context(id,goal_id,issue_id,start_ms,status) VALUES(?,?,?,?,?)",
			span.id, span.trace, span.issue, span.start, span.status); err != nil {
			return err
		}
		topic := "node"
		if span.trace != "" {
			topic = "goal:" + span.trace
		}
		return emit(tx, topic, "span.ended", span.view())
	})
}

func (d *Server) querySpans(where string, args ...any) ([]clientSpan, error) {
	rows, err := d.db.Query(`SELECT s.id,c.goal_id,c.issue_id,s.session_id,s.agent_id,s.name,c.status,c.start_ms,s.duration_ms
		FROM span_context c JOIN spans s ON s.id=c.id WHERE 1=1`+where, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	spans := []clientSpan{}
	for rows.Next() {
		var s clientSpan
		if err := rows.Scan(&s.id, &s.trace, &s.issue, &s.session, &s.agent, &s.name, &s.status, &s.start, &s.duration); err != nil {
			return nil, err
		}
		spans = append(spans, s)
	}
	return spans, rows.Err()
}

func spanViews(spans []clientSpan) []object {
	out := make([]object, 0, len(spans))
	for _, span := range spans {
		out = append(out, span.view())
	}
	return out
}

func (d *Server) goalTimeline(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("goal_id")
	if _, err := d.db.Get("goals", id); err != nil {
		return err
	}
	spans, err := d.querySpans(" AND c.goal_id=? ORDER BY c.start_ms,s.id", id)
	if err != nil {
		return err
	}
	reply(w, 200, object{"spans": spanViews(spans)})
	return nil
}

func (d *Server) listSpans(w http.ResponseWriter, r *http.Request, _ string) error {
	where, args := filters(r, map[string]string{"goal_id": "c.goal_id", "name": "s.name"})
	if raw := r.URL.Query().Get("min_duration_ms"); raw != "" {
		ms, err := strconv.ParseFloat(raw, 64)
		if err != nil || ms < 0 || math.IsNaN(ms) || math.IsInf(ms, 0) {
			return bad("min_duration_ms must be a nonnegative number")
		}
		where += " AND s.duration_ms>=?"
		args = append(args, ms)
	}
	if cursor := r.URL.Query().Get("cursor"); cursor != "" {
		where += " AND s.id<?"
		args = append(args, cursor)
	}
	limit := queryLimit(r)
	spans, err := d.querySpans(where+" ORDER BY s.id DESC LIMIT ?", append(args, limit+1)...)
	if err != nil {
		return err
	}
	var next any
	if len(spans) > limit {
		spans = spans[:limit]
		next = spans[limit-1].id
	}
	reply(w, 200, object{"items": spanViews(spans), "next_cursor": next})
	return nil
}

func spanSplit(spans []clientSpan, start, end int64) object {
	type point struct {
		at          int64
		kind, delta int
	}
	points := []point{}
	for _, span := range spans {
		kind := -1
		switch span.name {
		case "permission_wait":
			kind = 0
		case "tool_call", "check":
			kind = 1
		case "issue":
			kind = 2
		}
		first, last := max(start, span.start), min(end, span.start+span.duration)
		if kind >= 0 && first < last {
			points = append(points, point{first, kind, 1}, point{last, kind, -1})
		}
	}
	points = append(points, point{end, 3, 0})
	slices.SortFunc(points, func(a, b point) int {
		if a.at < b.at {
			return -1
		}
		if a.at > b.at {
			return 1
		}
		return 0
	})
	count := [4]int{}
	count[3] = 1
	durations := [4]int64{}
	at := start
	for _, p := range points {
		for k, n := range count {
			if n > 0 {
				durations[k] += p.at - at
				break
			}
		}
		count[p.kind] += p.delta
		at = p.at
	}
	return object{"waiting_on_you_ms": durations[0], "tools_ms": durations[1], "agents_ms": durations[2], "idle_ms": durations[3]}
}

func (d *Server) goalCost(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("goal_id")
	goal, err := d.db.Get("goals", id)
	if err != nil {
		return err
	}
	start, startErr := time.Parse(time.RFC3339Nano, stringValue(goal["started_at"]))
	end, endErr := time.Parse(time.RFC3339Nano, stringValue(goal["closed_at"]))
	if endErr != nil {
		end = time.Now()
	}
	if startErr != nil || start.After(end) {
		start = end
	}
	spans, err := d.querySpans(" AND c.goal_id=?", id)
	if err != nil {
		return err
	}
	rows, err := d.db.Query("SELECT r.data FROM runs r JOIN issues i ON i.id=r.parent WHERE i.parent=? ORDER BY r.id", id)
	if err != nil {
		return err
	}
	type agentCost struct {
		turn, tokens int64
		reported     bool
		ttft         []float64
		engine       string
	}
	agents := map[string]*agentCost{}
	var tokens, agentTime int64
	var cost float64
	var tokenReported, costReported bool
	for rows.Next() {
		run, err := store.ReadObject(rows)
		if err != nil {
			rows.Close()
			return err
		}
		agentID := stringValue(run["agent_id"])
		part := agents[agentID]
		if part == nil {
			part = &agentCost{}
			agents[agentID] = part
		}
		if engine := stringValue(run["engine"]); engine != "" {
			part.engine = engine
		}
		if ms, ok := run["elapsed_ms"].(float64); ok {
			part.turn += int64(ms)
			agentTime += int64(ms)
		}
		if ms, ok := run["ttft_ms"].(float64); ok {
			part.ttft = append(part.ttft, ms)
		}
		if usage := sub(run, "usage"); usage != nil {
			n := usageTokens(usage)
			tokens += n
			part.tokens += n
			tokenReported, part.reported = true, true
		}
		if amount, ok := run["cost"].(float64); ok {
			cost += amount
			costReported = true
		}
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	var issues int
	if err := d.db.QueryRow("SELECT count(*) FROM issues WHERE parent=?", id).Scan(&issues); err != nil {
		return err
	}
	byAgent := []object{}
	for agentID, part := range agents {
		var used any
		if part.reported {
			used = part.tokens
		}
		byAgent = append(byAgent, object{"agent_id": agentID, "engine_id": part.engine, "turn_ms": part.turn, "ttft_ms": percentile(part.ttft, 0.5), "tokens": used})
	}
	slices.SortFunc(byAgent, func(a, b object) int { return strings.Compare(stringValue(a["agent_id"]), stringValue(b["agent_id"])) })
	view := object{"wall_ms": end.UnixMilli() - start.UnixMilli(), "split": spanSplit(spans, start.UnixMilli(), end.UnixMilli()), "issues": issues,
		"agent_time_ms": agentTime, "tokens": nil, "cost": nil, "by_agent": byAgent}
	if tokenReported {
		view["tokens"] = tokens
	}
	if costReported {
		view["cost"] = math.Round(cost*1e9) / 1e9
	}
	reply(w, 200, view)
	return nil
}

func (d *Server) agentStats(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("agent_id")
	if _, err := d.db.Get("agents", id); err != nil {
		return err
	}
	since := time.Now().Add(-7 * 24 * time.Hour)
	var issues, done, failed int
	if err := d.db.QueryRow(`SELECT count(*),coalesce(sum(i.state='done'),0),coalesce(sum(i.state='failed'),0)
		FROM issues i WHERE json_extract(i.data,'$.agent_id')=? AND (
		json_extract(i.data,'$.created_at')>=? OR EXISTS(SELECT 1 FROM activity a
		WHERE a.action='issue.created' AND a.entity_id=i.id AND a.at>=?))`, id, since.UTC().Format(timeLayout), since.UnixMilli()).Scan(&issues, &done, &failed); err != nil {
		return err
	}
	rows, err := d.db.Query(`SELECT data FROM all_runs WHERE json_extract(data,'$.agent_id')=?
		AND json_extract(data,'$.created_at')>=?`, id, since.UTC().Format(timeLayout))
	if err != nil {
		return err
	}
	defer rows.Close()
	var ttft, turns, waits []float64
	var waited float64
	errors := 0
	for rows.Next() {
		run, err := store.ReadObject(rows)
		if err != nil {
			return err
		}
		if ms, ok := run["ttft_ms"].(float64); ok {
			ttft = append(ttft, ms)
		}
		if ms, ok := run["elapsed_ms"].(float64); ok {
			turns = append(turns, ms)
		}
		if ms, ok := run["permission_wait_ms"].(float64); ok && ms > 0 {
			waited += ms
			waits = append(waits, ms)
		}
		stop := stringValue(run["stop_reason"])
		if run["state"] == "failed" || stop != "" && stop != "end_turn" && stop != "cancelled" {
			errors++
		}
	}
	if err := rows.Err(); err != nil {
		return err
	}
	var success any
	if done+failed > 0 {
		success = float64(done) / float64(done+failed)
	}
	reply(w, 200, object{"window_days": 7, "issues": issues, "success_rate": success, "ttft_p50_ms": percentile(ttft, 0.5),
		"ttft_p95_ms": percentile(ttft, 0.95), "turn_p95_ms": percentile(turns, 0.95), "waited_ms": waited,
		"waited_on_you_p95_ms": percentile(waits, 0.95), "errors": errors})
	return nil
}
