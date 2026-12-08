package handlers

import (
	"context"
	"log/slog"
	"sync"
	"time"

	"factory/internal/acp"
	"factory/internal/goal"
	"factory/internal/mcp"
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

	agentMu          sync.Mutex
	agentWork        map[string]map[string]agentWork
	mu               sync.Mutex
	turns            map[string]context.CancelFunc
	active           map[string]int
	permissions      map[string]*approval
	workers          sync.WaitGroup
	hub              *stream.Hub
	writer           *store.Writer
	live             map[string]*liveEngine
	engineSlots      chan struct{}
	engineIdleNotice chan struct{}

	mcp      *mcp.Server
	MCPURL   string // set by bootstrap and tests; engines reach the factory tools here
	exec     goal.Executor
	reporter goal.IssueReporter
	checker  goal.Checker

	cardAnswerers []cardAnswerer
	budgetCards   sync.Map

	memory    *memoryState
	telemetry *telemetryState
}

func New(ctx context.Context, db *store.Store, root string, engines []acp.Engine) *Server {
	ctx, cancel := context.WithCancel(ctx)
	d := &Server{db: db, log: slog.Default(), ctx: ctx, stop: cancel, root: root, started: time.Now(),
		engines: map[string]acp.Engine{}, turns: map[string]context.CancelFunc{}, active: map[string]int{}, permissions: map[string]*approval{}, hub: stream.New(db.DB), writer: store.NewWriter(db.DB, slog.Default()), live: map[string]*liveEngine{},
		agentWork: map[string]map[string]agentWork{}, engineSlots: make(chan struct{}, 8), engineIdleNotice: make(chan struct{}, 1)}
	d.mcp, d.exec, d.reporter, d.checker = mcp.New(), goal.Nop{}, goal.Nop{}, goal.Nop{}
	go d.hub.Retain(ctx)
	d.initGoals()
	d.mcp.Handle("ask_user", "Ask a question in the current session. End the turn and wait for the user's answer.",
		`{"type":"object","required":["question"],"properties":{"question":{"type":"string"},"options":{"type":"array","items":{"type":"string"}}}}`, d.askUser)
	d.initIssues()
	d.initChecks()
	d.initAgentChat()
	d.initMemory()
	d.initTelemetry()
	for _, preset := range engines {
		d.engines[preset.ID()] = preset
	}
	return d
}

func (d *Server) Close() {
	d.mu.Lock()
	d.stop()
	d.mu.Unlock()
	d.workers.Wait()
	d.closeMemory()
	d.mu.Lock()
	live := d.live
	d.live = map[string]*liveEngine{}
	d.mu.Unlock()
	for _, l := range live {
		l.idle.Stop()
		l.close()
	}
	d.writer.Close()
}
