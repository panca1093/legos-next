package main

import (
	"context"
	"database/sql"
	"errors"
	"flag"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"sync"
	"syscall"
	"time"
)

const version = "0.2.0"

type engine struct {
	key, name, command string
	args               []string
}

func (e engine) id() string { return "eng_" + e.key }

func (e engine) api() object {
	_, err := exec.LookPath(e.command)
	status := "ready"
	if err != nil {
		status = "missing"
	}
	args := append([]string{}, e.args...)
	return object{"id": e.id(), "key": e.key, "name": e.name, "driver": "acp", "command": e.command, "args": args, "max_processes": 2, "status": status, "installed": err == nil}
}

var presets = []engine{
	{key: "claude", name: "Claude Code", command: "claude-agent-acp"},
	{key: "codex", name: "Codex", command: "codex-acp"},
	{key: "antigravity", name: "Antigravity", command: "agy", args: []string{"acp", "--process-per-session"}},
}

type daemon struct {
	db      *sql.DB
	log     *slog.Logger
	ctx     context.Context
	stop    context.CancelFunc
	root    string
	started time.Time
	engines map[string]engine
	code    string
	expires time.Time

	mu          sync.Mutex
	turns       map[string]context.CancelFunc
	active      map[string]int
	permissions map[string]*approval
	workers     sync.WaitGroup
	eventMu     sync.Mutex
	changed     chan struct{}
}

func newDaemon(ctx context.Context, db *sql.DB, root string, engines []engine) *daemon {
	ctx, cancel := context.WithCancel(ctx)
	d := &daemon{db: db, log: slog.Default(), ctx: ctx, stop: cancel, root: root, started: time.Now(),
		engines: map[string]engine{}, code: secret(12), expires: time.Now().Add(10 * time.Minute),
		turns: map[string]context.CancelFunc{}, active: map[string]int{}, permissions: map[string]*approval{}, changed: make(chan struct{})}
	for _, preset := range engines {
		d.engines[preset.id()] = preset
	}
	return d
}

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	if err := run(ctx, os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string) error {
	if len(args) == 0 {
		return errors.New("usage: factory migrate | serve | engine:test <claude|codex|antigravity>")
	}
	if args[0] == "engine:test" {
		if len(args) < 2 {
			return errors.New("usage: factory engine:test <claude|codex|antigravity|pi> [-executable path]")
		}
		flags := flag.NewFlagSet("engine:test", flag.ContinueOnError)
		override := flags.String("executable", "", "adapter executable for this probe")
		if err := flags.Parse(args[2:]); err != nil {
			return err
		}
		if flags.NArg() != 0 {
			return errors.New("unexpected engine:test arguments")
		}
		probePresets := append(append([]engine(nil), presets...), engine{key: "pi", name: "Pi", command: "pi-acp"})
		for _, preset := range probePresets {
			if preset.key == args[1] {
				if *override != "" {
					preset.command = *override
				}
				result, err := probeEngine(ctx, preset)
				if err != nil {
					return err
				}
				fmt.Println(encode(result))
				return nil
			}
		}
		return errors.New("unknown engine")
	}
	if args[0] != "migrate" && args[0] != "serve" {
		return fmt.Errorf("unknown command %q", args[0])
	}
	flags := flag.NewFlagSet(args[0], flag.ContinueOnError)
	data := flags.String("data", ".factory", "daemon data directory")
	port := flags.Int("port", 7420, "loopback HTTP port")
	if err := flags.Parse(args[1:]); err != nil {
		return err
	}
	if flags.NArg() != 0 {
		return errors.New("unexpected command arguments")
	}
	root, err := filepath.Abs(*data)
	if err != nil {
		return err
	}
	db, err := openStore(filepath.Join(root, "legos.db"))
	if err != nil {
		return err
	}
	defer db.Close()
	if args[0] == "migrate" {
		var vecVersion string
		if err := db.QueryRow("SELECT vec_version()").Scan(&vecVersion); err != nil {
			return err
		}
		fmt.Println("M1 schema ready, sqlite-vec", vecVersion)
		return nil
	}
	d := newDaemon(ctx, db, root, presets)
	if err := d.recoverPermissions(); err != nil {
		return err
	}
	handler, err := d.routes()
	if err != nil {
		return err
	}
	server := &http.Server{Handler: handler, ReadHeaderTimeout: 5 * time.Second}
	listener, err := net.Listen("tcp4", fmt.Sprintf("127.0.0.1:%d", *port))
	if err != nil {
		d.stop()
		return err
	}
	fmt.Fprintf(os.Stderr, "Legos listening at http://%s\nPairing code (10 minutes): %s\n", listener.Addr(), d.code)
	exited := make(chan error, 1)
	go func() { exited <- server.Serve(listener) }()
	select {
	case err = <-exited:
	case <-ctx.Done():
		shutdown, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		err = server.Shutdown(shutdown)
		cancel()
	}
	d.stop()
	d.workers.Wait()
	if errors.Is(err, http.ErrServerClosed) {
		return nil
	}
	return err
}
