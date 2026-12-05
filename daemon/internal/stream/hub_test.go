package stream

import (
	"context"
	"database/sql"
	"fmt"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"factory/internal/store"

	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"
)

type rig struct {
	db      *sql.DB
	hub     *Hub
	url     string
	ctx     context.Context
	revoked atomic.Bool
}

type obj = map[string]any

func newRig(t *testing.T) *rig {
	t.Helper()
	s, err := store.Open(filepath.Join(t.TempDir(), "d.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { s.Close() })
	r := &rig{db: s.DB, hub: New(s.DB)}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, req *http.Request) {
		r.hub.Serve(req.Context(), w, req, func() bool { return !r.revoked.Load() })
	}))
	t.Cleanup(server.Close)
	ctx, cancel := context.WithTimeout(t.Context(), 30*time.Second)
	t.Cleanup(cancel)
	r.ctx, r.url = ctx, strings.Replace(server.URL, "http", "ws", 1)
	return r
}

func (r *rig) emit(t *testing.T, topic, data string) {
	t.Helper()
	if _, err := r.db.Exec("INSERT INTO events(topic,type,data) VALUES(?,?,?)", topic, "t", `{"v":"`+data+`"}`); err != nil {
		t.Error(err)
	}
	r.hub.Notify()
}

func (r *rig) dial(t *testing.T, ops ...any) *websocket.Conn {
	t.Helper()
	c, _, err := websocket.Dial(r.ctx, r.url, nil)
	if err != nil {
		t.Fatal(err)
	}
	c.SetReadLimit(1 << 20)
	t.Cleanup(func() { c.CloseNow() })
	for _, op := range ops {
		if err := wsjson.Write(r.ctx, c, op); err != nil {
			t.Fatal(err)
		}
	}
	return c
}

func (r *rig) read(t *testing.T, c *websocket.Conn) map[string]any {
	t.Helper()
	var m map[string]any
	if err := wsjson.Read(r.ctx, c, &m); err != nil {
		t.Fatal(err)
	}
	return m
}

func TestResume500EventsInOrderNoDuplicates(t *testing.T) {
	r := newRig(t)
	c := r.dial(t, obj{"op": "hello"}, obj{"op": "subscribe", "topics": []string{"node"}})
	if w := r.read(t, c); w["op"] != "welcome" || w["seq"] != float64(0) || w["oldest_seq"] != float64(1) || w["server_time"] == nil {
		t.Fatalf("welcome: %v", w)
	}
	r.emit(t, "node", "first")
	last := int64(r.read(t, c)["seq"].(float64))
	c.CloseNow()

	for i := 0; i < 500; i++ {
		r.emit(t, "node", fmt.Sprint(i))
	}
	c = r.dial(t, obj{"op": "hello"}, obj{"op": "subscribe", "topics": []string{"node"}}, obj{"op": "resume", "after": last})
	r.read(t, c)
	for i := 0; i < 500; i++ {
		ev := r.read(t, c)
		if int64(ev["seq"].(float64)) != last+int64(i)+1 {
			t.Fatalf("event %d has seq %v", i, ev["seq"])
		}
	}
	wsjson.Write(r.ctx, c, obj{"op": "ping"})
	if m := r.read(t, c); m["op"] != "pong" {
		t.Fatalf("extra frame after 500 events: %v", m)
	}
}

func TestResumeFiltersTopicsAndIncludesEventsDuringReplay(t *testing.T) {
	r := newRig(t)
	for i := 1; i <= 300; i++ {
		topic := "needs"
		if i%3 == 0 {
			topic = "space:other"
		}
		r.emit(t, topic, "x")
	}
	c := r.dial(t, obj{"op": "subscribe", "topics": []string{"needs"}}, obj{"op": "resume", "after": 0})
	done := make(chan struct{})
	var prev int64
	seen := 0
	for seen < 200+50 {
		ev := r.read(t, c)
		if seen == 0 {
			go func() {
				defer close(done)
				for i := 0; i < 50; i++ {
					r.emit(t, "needs", "live")
					r.emit(t, "space:other", "live")
				}
			}()
		}
		seq := int64(ev["seq"].(float64))
		if seq <= prev || ev["topic"] != "needs" {
			t.Fatalf("bad event after %d: %v", prev, ev)
		}
		prev = seq
		seen++
	}
	<-done
}

func TestResyncRequiredOutsideReplayWindow(t *testing.T) {
	r := newRig(t)
	for i := 0; i < 10; i++ {
		r.emit(t, "node", "x")
	}
	if _, err := r.db.Exec("UPDATE event_times SET at=? WHERE seq<=6", time.Now().Add(-8*24*time.Hour).Unix()); err != nil {
		t.Fatal(err)
	}
	if err := r.hub.Prune(r.ctx); err != nil {
		t.Fatal(err)
	}
	c := r.dial(t, obj{"op": "subscribe", "topics": []string{"node"}}, obj{"op": "resume", "after": 2})
	if m := r.read(t, c); m["op"] != "resync_required" || m["oldest_seq"] != float64(7) {
		t.Fatalf("resync: %v", m)
	}
	wsjson.Write(r.ctx, c, obj{"op": "resume", "after": 6})
	if m := r.read(t, c); m["seq"] != float64(7) {
		t.Fatalf("boundary resume: %v", m)
	}
}

func (r *rig) closeCodes() chan websocket.StatusCode {
	ch := make(chan websocket.StatusCode, 4)
	r.hub.onClose = func(c websocket.StatusCode) { ch <- c }
	return ch
}

func (r *rig) bulk(t *testing.T, n int) {
	t.Helper()
	payload := `{"v":"` + strings.Repeat("x", 8000) + `"}`
	for i := 0; i < n; i++ {
		if _, err := r.db.Exec("INSERT INTO events(topic,type,data) VALUES('node','t',?)", payload); err != nil {
			t.Fatal(err)
		}
	}
	r.hub.Notify()
}

func TestSlowConsumerNeverReadsClosed4008(t *testing.T) {
	r := newRig(t)
	codes := r.closeCodes()
	r.dial(t, obj{"op": "subscribe", "topics": []string{"node"}})
	time.Sleep(400 * time.Millisecond)
	r.bulk(t, 5000)
	select {
	case c := <-codes:
		if c != 4008 {
			t.Fatalf("close code %d", c)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("no 4008 close")
	}
}

func TestRevokedCloseNotBehindBacklog(t *testing.T) {
	r := newRig(t)
	codes := r.closeCodes()
	c := r.dial(t, obj{"op": "subscribe", "topics": []string{"node"}})
	time.Sleep(400 * time.Millisecond)
	r.bulk(t, 800)
	time.Sleep(300 * time.Millisecond)
	r.revoked.Store(true)
	select {
	case code := <-codes:
		if code != 4003 {
			t.Fatalf("close code %d", code)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("no 4003 close")
	}
	n := 0
	for {
		var m map[string]any
		if err := wsjson.Read(r.ctx, c, &m); err != nil {
			break
		}
		n++
	}
	if n >= 800 {
		t.Fatalf("received full backlog (%d) before close", n)
	}
}

func TestResumeAfterSubscribeNeverRewindsBelowDelivered(t *testing.T) {
	r := newRig(t)
	for i := 1; i <= 5; i++ {
		r.emit(t, "node", "x")
	}
	c := r.dial(t, obj{"op": "hello"}, obj{"op": "subscribe", "topics": []string{"node"}})
	if w := r.read(t, c); w["op"] != "welcome" {
		t.Fatalf("welcome: %v", w)
	}
	r.emit(t, "node", "x")
	wsjson.Write(r.ctx, c, obj{"op": "resume", "after": 2})
	for want := int64(3); want <= 6; want++ {
		if m := r.read(t, c); m["seq"] != float64(want) {
			t.Fatalf("want seq %d, got %v", want, m)
		}
	}

	late := r.dial(t, obj{"op": "hello"}, obj{"op": "subscribe", "topics": []string{"node"}})
	r.read(t, late)
	time.Sleep(2 * resumeGrace)
	r.emit(t, "node", "x")
	if m := r.read(t, late); m["seq"] != float64(7) {
		t.Fatalf("live after grace: %v", m)
	}
	wsjson.Write(r.ctx, late, obj{"op": "resume", "after": 2})
	if m := r.read(t, late); m["op"] != "resync_required" {
		t.Fatalf("late resume: %v", m)
	}
}

func TestRevokedClosed4003AndUnknownOp(t *testing.T) {
	r := newRig(t)
	c := r.dial(t, obj{"op": "bogus"})
	if m := r.read(t, c); m["op"] != "error" || m["code"] != "validation_failed" {
		t.Fatalf("unknown op: %v", m)
	}
	wsjson.Write(r.ctx, c, obj{"op": "subscribe", "topics": []string{"node"}})
	r.revoked.Store(true)
	var m map[string]any
	if err := wsjson.Read(r.ctx, c, &m); websocket.CloseStatus(err) != 4003 {
		t.Fatalf("revoked close: %v", err)
	}
}
