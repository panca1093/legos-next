package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"net/http"
	"strings"
	"time"

	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"
)

type approval struct {
	options map[string]bool
	done    chan object
}

func (d *daemon) requestPermission(ctx context.Context, session, agent, native string, params json.RawMessage) object {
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
	pending := &approval{options: map[string]bool{}, done: make(chan object, 1)}
	for _, option := range request.Options {
		if option.ID == "" || pending.options[option.ID] {
			return cancelled
		}
		pending.options[option.ID] = true
	}
	if len(pending.options) == 0 {
		return cancelled
	}
	start := time.Now()
	defer d.span(session, agent, "permission_wait", start)
	id := newID("prm")
	var toolCall object
	if err := json.Unmarshal(request.ToolCall, &toolCall); err != nil {
		return cancelled
	}
	value := object{"id": id, "session_id": session, "agent_id": agent, "tool_call": toolCall, "options": request.Options,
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

func (d *daemon) answerPermission(w http.ResponseWriter, r *http.Request, device string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	option := stringValue(input["option_id"])
	if option == "" || input["remember"] == true {
		return bad("Choose an option for this request. Persistent rules are unavailable in this slice")
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	id := r.PathValue("permission_id")
	value, err := readObject(d.db.QueryRow("SELECT data FROM permissions WHERE id=?", id))
	if err != nil {
		return err
	}
	pending, ok := d.permissions[id]
	if !ok {
		return problem{409, "already_answered", "This permission is closed"}
	}
	if !pending.options[option] {
		return bad("The engine did not offer this option")
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		return resolvePermission(tx, value, "selected", option, device)
	}); err != nil {
		return err
	}
	pending.done <- object{"outcome": object{"outcome": "selected", "optionId": option}}
	delete(d.permissions, id)
	reply(w, 200, value)
	return nil
}

func (d *daemon) listPermissions(w http.ResponseWriter, r *http.Request, _ string) error {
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
		item, err := readObject(rows)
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

type streamOp struct {
	Op     string   `json:"op"`
	Topics []string `json:"topics"`
	After  int64    `json:"after"`
}

type streamEvent struct {
	Op    string          `json:"op"`
	Seq   int64           `json:"seq"`
	Topic string          `json:"topic"`
	Type  string          `json:"type"`
	Data  json.RawMessage `json:"data"`
}

func (d *daemon) stream(w http.ResponseWriter, r *http.Request, _ string) error {
	conn, err := websocket.Accept(w, r, nil)
	if err != nil {
		return nil
	}
	defer conn.CloseNow()
	conn.SetReadLimit(16 << 10)
	ctx, cancel := context.WithCancel(d.ctx)
	defer cancel()
	in := make(chan streamOp)
	go func() {
		defer cancel()
		for {
			var op streamOp
			if err := wsjson.Read(ctx, conn, &op); err != nil {
				return
			}
			select {
			case in <- op:
			case <-ctx.Done():
				return
			}
		}
	}()
	write := func(value any) error {
		deadline, stop := context.WithTimeout(ctx, 5*time.Second)
		defer stop()
		return wsjson.Write(deadline, conn, value)
	}
	var cursor int64
	head := func() (int64, error) {
		var seq int64
		err := d.db.QueryRowContext(ctx, "SELECT COALESCE(MAX(seq),0) FROM events").Scan(&seq)
		return seq, err
	}
	cursor, err = head()
	if err != nil {
		return nil
	}
	topics := map[string]bool{}
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for ctx.Err() == nil {
		d.eventMu.Lock()
		changed := d.changed
		d.eventMu.Unlock()

		if len(topics) > 0 {
			if _, err := d.authenticate(r); err != nil {
				_ = conn.Close(websocket.StatusPolicyViolation, "device revoked")
				return nil
			}
			events, err := d.eventsAfter(ctx, cursor)
			if err != nil {
				return nil
			}
			for _, event := range events {
				cursor = event.Seq
				if topics[event.Topic] && write(event) != nil {
					return nil
				}
			}
			if len(events) == 256 {
				continue
			}
		}

		select {
		case <-ctx.Done():
			return nil
		case <-changed:
		case <-ticker.C:
			if _, err := d.authenticate(r); err != nil {
				_ = conn.Close(websocket.StatusPolicyViolation, "device revoked")
				return nil
			}
		case op := <-in:
			var response object
			switch op.Op {
			case "hello":
				response = object{"op": "welcome", "seq": cursor}
			case "ping":
				response = object{"op": "pong"}
			case "subscribe", "unsubscribe":
				for _, topic := range op.Topics {
					if op.Op == "unsubscribe" {
						delete(topics, topic)
					} else if len(topics) < 128 && len(topic) <= 64 &&
						(topic == "node" || topic == "needs" || strings.HasPrefix(topic, "session:") || strings.HasPrefix(topic, "space:")) {
						topics[topic] = true
					}
				}
			case "resume":
				latest, err := head()
				if err != nil {
					return nil
				}
				if op.After < 0 || op.After > latest {
					response = object{"op": "resync_required", "oldest_seq": 0}
				} else {
					cursor = op.After
				}
			default:
				response = object{"op": "error", "code": "validation_failed", "detail": "Unknown stream operation"}
			}
			if response != nil && write(response) != nil {
				return nil
			}
		}
	}
	return nil
}

func (d *daemon) eventsAfter(ctx context.Context, cursor int64) ([]streamEvent, error) {
	rows, err := d.db.QueryContext(ctx, "SELECT seq,topic,type,data FROM events WHERE seq>? ORDER BY seq LIMIT 256", cursor)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	events := make([]streamEvent, 0, 16)
	for rows.Next() {
		var event streamEvent
		var data string
		event.Op = "event"
		if err := rows.Scan(&event.Seq, &event.Topic, &event.Type, &data); err != nil {
			return nil, err
		}
		event.Data = json.RawMessage(data)
		events = append(events, event)
	}
	return events, rows.Err()
}
