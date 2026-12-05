package stream

import (
	"context"
	"database/sql"
	"encoding/json"
	"net/http"
	"strings"
	"sync"
	"time"

	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"
)

type Hub struct {
	db      *sql.DB
	mu      sync.Mutex
	changed chan struct{}
}

func New(db *sql.DB) *Hub {
	return &Hub{db: db, changed: make(chan struct{})}
}

func (h *Hub) Notify() {
	h.mu.Lock()
	defer h.mu.Unlock()
	close(h.changed)
	h.changed = make(chan struct{})
}

type streamOp struct {
	Op     string   `json:"op"`
	Topics []string `json:"topics"`
	After  int64    `json:"after"`
}

type Event struct {
	Op    string          `json:"op"`
	Seq   int64           `json:"seq"`
	Topic string          `json:"topic"`
	Type  string          `json:"type"`
	Data  json.RawMessage `json:"data"`
}

func (h *Hub) Serve(ctx context.Context, w http.ResponseWriter, r *http.Request, authorized func() bool) error {
	conn, err := websocket.Accept(w, r, nil)
	if err != nil {
		return nil
	}
	defer conn.CloseNow()
	conn.SetReadLimit(16 << 10)
	ctx, cancel := context.WithCancel(ctx)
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
		err := h.db.QueryRowContext(ctx, "SELECT COALESCE(MAX(seq),0) FROM events").Scan(&seq)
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
		h.mu.Lock()
		changed := h.changed
		h.mu.Unlock()

		if len(topics) > 0 {
			if !authorized() {
				_ = conn.Close(websocket.StatusPolicyViolation, "device revoked")
				return nil
			}
			events, err := h.eventsAfter(ctx, cursor)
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
			if !authorized() {
				_ = conn.Close(websocket.StatusPolicyViolation, "device revoked")
				return nil
			}
		case op := <-in:
			var response map[string]any
			switch op.Op {
			case "hello":
				response = map[string]any{"op": "welcome", "seq": cursor}
			case "ping":
				response = map[string]any{"op": "pong"}
			case "subscribe", "unsubscribe":
				for _, topic := range op.Topics {
					if op.Op == "unsubscribe" {
						delete(topics, topic)
					} else if len(topics) < 128 && len(topic) <= 64 &&
						(topic == "node" || topic == "needs" || strings.HasPrefix(topic, "session:") || strings.HasPrefix(topic, "space:") || strings.HasPrefix(topic, "goal:") || strings.HasPrefix(topic, "issue:") || strings.HasPrefix(topic, "agent:")) {
						topics[topic] = true
					}
				}
			case "resume":
				latest, err := head()
				if err != nil {
					return nil
				}
				if op.After < 0 || op.After > latest {
					response = map[string]any{"op": "resync_required", "oldest_seq": 0}
				} else {
					cursor = op.After
				}
			default:
				response = map[string]any{"op": "error", "code": "validation_failed", "detail": "Unknown stream operation"}
			}
			if response != nil && write(response) != nil {
				return nil
			}
		}
	}
	return nil
}

func (h *Hub) eventsAfter(ctx context.Context, cursor int64) ([]Event, error) {
	rows, err := h.db.QueryContext(ctx, "SELECT seq,topic,type,data FROM events WHERE seq>? ORDER BY seq LIMIT 256", cursor)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	events := make([]Event, 0, 16)
	for rows.Next() {
		var event Event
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
