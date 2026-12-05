package handlers

import (
	"context"
	"log/slog"
	"sync"
	"time"

	"factory/internal/acp"
	"factory/internal/store"
	"factory/internal/stream"
)

type Server struct {
	db      *store.Store
	log     *slog.Logger
	ctx     context.Context
	stop    context.CancelFunc
	root    string
	started time.Time
	engines map[string]acp.Engine

	mu          sync.Mutex
	turns       map[string]context.CancelFunc
	active      map[string]int
	permissions map[string]*approval
	workers     sync.WaitGroup
	hub         *stream.Hub
	writer      *store.Writer
	live        map[string]*liveEngine
}

func New(ctx context.Context, db *store.Store, root string, engines []acp.Engine) *Server {
	ctx, cancel := context.WithCancel(ctx)
	d := &Server{db: db, log: slog.Default(), ctx: ctx, stop: cancel, root: root, started: time.Now(),
		engines: map[string]acp.Engine{}, turns: map[string]context.CancelFunc{}, active: map[string]int{}, permissions: map[string]*approval{}, hub: stream.New(db.DB), writer: store.NewWriter(db.DB, slog.Default()), live: map[string]*liveEngine{}}
	for _, preset := range engines {
		d.engines[preset.ID()] = preset
	}
	return d
}

func (d *Server) Close() {
	d.stop()
	d.workers.Wait()
	d.mu.Lock()
	live := d.live
	d.live = map[string]*liveEngine{}
	d.mu.Unlock()
	for _, l := range live {
		l.idle.Stop()
		l.peer.Close()
	}
	d.writer.Close()
}
