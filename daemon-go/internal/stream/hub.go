package stream

import (
	"context"
	"database/sql"
	"encoding/json"
	"net/http"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"
)

type Hub struct {
	db      *sql.DB
	now     func() time.Time
	mu      sync.Mutex
	changed chan struct{}
	onClose func(websocket.StatusCode)
}

func New(db *sql.DB) *Hub {
	return &Hub{db: db, now: time.Now, changed: make(chan struct{})}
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

const (
	replayWindow = 7 * 24 * time.Hour
	queueSize    = 1024
	resumeGrace  = 250 * time.Millisecond
	codeRevoked  = websocket.StatusCode(4003)
	codeSlow     = websocket.StatusCode(4008)
)

func validTopic(topic string) bool {
	if len(topic) > 64 {
		return false
	}
	if topic == "node" || topic == "needs" {
		return true
	}
	for _, prefix := range []string{"session:", "space:", "goal:", "issue:", "agent:"} {
		if strings.HasPrefix(topic, prefix) {
			return true
		}
	}
	return false
}

func (h *Hub) bounds(ctx context.Context) (head, oldest int64, err error) {
	err = h.db.QueryRowContext(ctx, "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name='events'),0), COALESCE((SELECT MIN(seq) FROM events),0)").Scan(&head, &oldest)
	if oldest == 0 {
		oldest = head + 1
	}
	return
}

func (h *Hub) Prune(ctx context.Context) error {
	cutoff := h.now().Add(-replayWindow).Unix()
	tx, err := h.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if _, err := tx.ExecContext(ctx, "DELETE FROM events WHERE seq IN (SELECT seq FROM event_times WHERE at<?)", cutoff); err != nil {
		return err
	}
	if _, err := tx.ExecContext(ctx, "DELETE FROM event_times WHERE at<?", cutoff); err != nil {
		return err
	}
	return tx.Commit()
}

func (h *Hub) Retain(ctx context.Context) {
	ticker := time.NewTicker(time.Hour)
	defer ticker.Stop()
	for {
		_ = h.Prune(ctx)
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
	}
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

	out := make(chan any, queueSize)
	var closeOnce sync.Once
	var code websocket.StatusCode
	var reason string
	var urgent atomic.Bool
	urgentDone := make(chan struct{})
	closeWith := func(c websocket.StatusCode, why string) {
		closeOnce.Do(func() {
			code, reason = c, why
			if c == codeRevoked || c == codeSlow {
				urgent.Store(true)
				go func() {
					defer close(urgentDone)
					if h.onClose != nil {
						h.onClose(c)
					}
					t := time.AfterFunc(2*time.Second, func() { conn.CloseNow() })
					defer t.Stop()
					_ = conn.Close(c, why)
				}()
			}
			close(out)
		})
	}
	writerDone := make(chan struct{})
	go func() {
		defer close(writerDone)
		for value := range out {
			if urgent.Load() {
				continue
			}
			deadline, stop := context.WithTimeout(ctx, 30*time.Second)
			err := wsjson.Write(deadline, conn, value)
			stop()
			if err != nil {
				cancel()
				for range out {
				}
				return
			}
		}
		if !urgent.Load() {
			_ = conn.Close(code, reason)
		}
	}()
	defer func() {
		closeWith(websocket.StatusNormalClosure, "")
		<-writerDone
		if urgent.Load() {
			<-urgentDone
		}
	}()
	enqueue := func(value any) bool {
		select {
		case out <- value:
			return true
		default:
		}
		wait := time.NewTimer(time.Second)
		defer wait.Stop()
		select {
		case out <- value:
			return true
		case <-wait.C:
			closeWith(codeSlow, "slow consumer")
			return false
		case <-ctx.Done():
			return false
		}
	}

	head, _, err := h.bounds(ctx)
	if err != nil {
		return nil
	}
	cursor, started := head, false
	var sent int64
	var grace <-chan time.Time
	topics := map[string]bool{}
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for ctx.Err() == nil {
		h.mu.Lock()
		changed := h.changed
		h.mu.Unlock()

		if len(topics) > 0 {
			if !authorized() {
				closeWith(codeRevoked, "device revoked")
				return nil
			}
		}
		if started && len(topics) > 0 {
			events, err := h.eventsAfter(ctx, cursor)
			if err != nil {
				return nil
			}
			for _, event := range events {
				cursor = event.Seq
				if topics[event.Topic] {
					if !enqueue(event) {
						return nil
					}
					sent = event.Seq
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
		case <-grace:
			grace, started = nil, true
		case <-ticker.C:
			if !authorized() {
				closeWith(codeRevoked, "device revoked")
				return nil
			}
		case op := <-in:
			var response map[string]any
			switch op.Op {
			case "hello":
				head, oldest, err := h.bounds(ctx)
				if err != nil {
					return nil
				}
				if len(topics) == 0 {
					cursor = head
				}
				response = map[string]any{"op": "welcome", "seq": head, "oldest_seq": oldest, "server_time": h.now().UTC().Format(time.RFC3339)}
			case "ping":
				response = map[string]any{"op": "pong", "server_time": h.now().UTC().Format(time.RFC3339)}
			case "subscribe", "unsubscribe":
				rejected := false
				for _, topic := range op.Topics {
					if op.Op == "unsubscribe" {
						delete(topics, topic)
					} else if validTopic(topic) && (topics[topic] || len(topics) < 128) {
						topics[topic] = true
						if grace == nil && !started {
							grace = time.After(resumeGrace)
						}
					} else {
						rejected = true
					}
				}
				if rejected {
					response = map[string]any{"op": "error", "code": "validation_failed", "detail": "Invalid or excess topic"}
				}
			case "resume":
				head, oldest, err := h.bounds(ctx)
				if err != nil {
					return nil
				}
				if op.After < 0 || op.After > head || op.After < oldest-1 || op.After < sent {
					response = map[string]any{"op": "resync_required", "oldest_seq": oldest}
				} else {
					cursor, started, grace = op.After, true, nil
				}
			default:
				response = map[string]any{"op": "error", "code": "validation_failed", "detail": "Unknown stream operation"}
			}
			if response != nil && !enqueue(response) {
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
