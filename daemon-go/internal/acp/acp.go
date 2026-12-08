package acp

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"sync"
	"time"
)

type Message struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id,omitempty"`
	Method  string          `json:"method,omitempty"`
	Params  json.RawMessage `json:"params,omitempty"`
	Result  json.RawMessage `json:"result,omitempty"`
	Error   *RPCError       `json:"error,omitempty"`
}

type RPCError struct {
	Code    int    `json:"code"`
	Message string `json:"message"`
}

type Peer struct {
	cmd      *exec.Cmd
	input    io.WriteCloser
	output   io.ReadCloser
	stop     context.CancelFunc
	replies  chan Message
	readDone chan struct{}
	readErr  error
	writeMu  sync.Mutex
	nextID   int
	frame    func(string, Message, int)
	stderr   *tail
}

const stderrTail = 2048

type tail struct {
	mu sync.Mutex
	b  []byte
}

func (t *tail) Write(p []byte) (int, error) {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.b = append(t.b, p...)
	if len(t.b) > stderrTail {
		t.b = t.b[len(t.b)-stderrTail:]
	}
	return len(p), nil
}

// StderrTail returns the last 2 KB the engine wrote to stderr.
func (p *Peer) StderrTail() string {
	p.stderr.mu.Lock()
	defer p.stderr.mu.Unlock()
	return string(p.stderr.b)
}

func Spawn(ctx context.Context, e Engine, cwd string, frame func(string, Message, int)) (*Peer, error) {
	runCtx, stop := context.WithCancel(context.WithoutCancel(ctx))
	cmd := exec.CommandContext(runCtx, e.Command, e.Args...)
	cmd.Dir = cwd
	cmd.WaitDelay = 2 * time.Second
	for _, pair := range os.Environ() {
		if !strings.HasPrefix(pair, "FACTORY_") {
			cmd.Env = append(cmd.Env, pair)
		}
	}
	cmd.Env = append(cmd.Env, e.Env...)
	errTail := &tail{}
	cmd.Stderr = errTail
	input, err := cmd.StdinPipe()
	if err != nil {
		stop()
		return nil, err
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		input.Close()
		stop()
		return nil, err
	}
	if err := cmd.Start(); err != nil {
		input.Close()
		stdout.Close()
		stop()
		return nil, err
	}
	p := &Peer{cmd: cmd, input: input, output: stdout, stop: stop, replies: make(chan Message, 32), readDone: make(chan struct{}), frame: frame, stderr: errTail}
	go func() {
		defer close(p.readDone)
		defer close(p.replies)
		reader := bufio.NewScanner(stdout)
		reader.Buffer(make([]byte, 64<<10), (16<<20)+1)
		for reader.Scan() {
			var message Message
			if err := json.Unmarshal(reader.Bytes(), &message); err != nil || message.JSONRPC != "2.0" {
				p.readErr = errors.New("invalid ACP frame")
				return
			}
			p.frame("in", message, len(reader.Bytes()))
			select {
			case p.replies <- message:
			case <-runCtx.Done():
				return
			}
		}
		p.readErr = reader.Err()
	}()
	return p, nil
}

func Raw(value any) json.RawMessage {
	data, err := json.Marshal(value)
	if err != nil {
		panic(err)
	}
	return data
}

func (p *Peer) Write(message Message) error {
	message.JSONRPC = "2.0"
	line := string(Raw(message)) + "\n"
	p.writeMu.Lock()
	defer p.writeMu.Unlock()
	if f, ok := p.input.(*os.File); ok {
		_ = f.SetWriteDeadline(time.Now().Add(5 * time.Second))
	}
	if _, err := io.WriteString(p.input, line); err != nil {
		return err
	}
	p.frame("out", message, len(line)-1)
	return nil
}

func (p *Peer) Call(ctx context.Context, method string, params any, incoming func(Message) error) (json.RawMessage, error) {
	p.nextID++
	id := strconv.Itoa(p.nextID)
	if err := p.Write(Message{ID: json.RawMessage(id), Method: method, Params: Raw(params)}); err != nil {
		return nil, err
	}
	for {
		select {
		case <-ctx.Done():
			return nil, ctx.Err()
		case msg, ok := <-p.replies:
			if !ok {
				<-p.readDone
				if p.readErr != nil {
					return nil, p.readErr
				}
				return nil, io.ErrUnexpectedEOF
			}
			if msg.Method != "" {
				if err := incoming(msg); err != nil {
					return nil, err
				}
			} else if string(msg.ID) == id {
				if msg.Error != nil {
					return nil, fmt.Errorf("%s rejected by engine (ACP %d): %s", method, msg.Error.Code, msg.Error.Message)
				}
				return msg.Result, nil
			}
		}
	}
}

func (p *Peer) Reject(msg Message) error {
	if len(msg.ID) == 0 {
		return nil
	}
	return p.Write(Message{ID: msg.ID, Error: &RPCError{-32601, "Request unsupported by this client"}})
}

func (p *Peer) Alive() bool {
	select {
	case <-p.readDone:
		return false
	default:
		return true
	}
}

func (p *Peer) Stop() { p.stop() }

func (p *Peer) Close() {
	p.stop()
	p.input.Close()
	p.output.Close()
	<-p.readDone
	_ = p.cmd.Wait()
}

func (p *Peer) Initialize(ctx context.Context) (map[string]any, error) {
	ctx, cancel := context.WithTimeout(ctx, 12*time.Second)
	defer cancel()
	value, err := p.Call(ctx, "initialize", map[string]any{
		"protocolVersion": 1, "clientCapabilities": map[string]any{}, "clientInfo": map[string]any{"name": "legos", "version": Version},
	}, p.Reject)
	if err != nil {
		return nil, err
	}
	var result map[string]any
	if err := json.Unmarshal(value, &result); err != nil {
		return nil, err
	}
	if result["protocolVersion"] != float64(1) {
		return nil, errors.New("engine did not negotiate ACP v1")
	}
	return result, nil
}

func Probe(ctx context.Context, e Engine) (map[string]any, error) { return probe(ctx, e, false, nil) }

// TestSession is Probe plus session/new in a temp dir; it never sends a prompt. With skillDirs it passes them as
// additionalDirectories and reports the command names the engine lists in available_commands_update.
func TestSession(ctx context.Context, e Engine, skillDirs []string) (map[string]any, error) {
	return probe(ctx, e, true, skillDirs)
}

func commandNames(m Message) (names []string, ok bool) {
	var u struct {
		Update struct {
			Kind     string `json:"sessionUpdate"`
			Commands []struct {
				Name string `json:"name"`
			} `json:"availableCommands"`
		} `json:"update"`
	}
	if m.Method != "session/update" || json.Unmarshal(m.Params, &u) != nil || u.Update.Kind != "available_commands_update" {
		return nil, false
	}
	for _, c := range u.Update.Commands {
		names = append(names, c.Name)
	}
	return names, true
}

func probe(ctx context.Context, e Engine, newSession bool, skillDirs []string) (map[string]any, error) {
	start := time.Now()
	dir := ""
	if newSession {
		var err error
		if dir, err = os.MkdirTemp("", "legos-probe-"); err != nil {
			return nil, err
		}
		defer os.RemoveAll(dir)
	}
	p, err := Spawn(ctx, e, dir, func(string, Message, int) {})
	if err != nil {
		return nil, err
	}
	defer p.Close()
	spawned := time.Now()
	caps, err := p.Initialize(ctx)
	if err != nil {
		return nil, err
	}
	initialized := time.Now()
	var commands []string
	if newSession {
		sessionCtx, cancel := context.WithTimeout(ctx, 25*time.Second)
		defer cancel()
		params := map[string]any{"cwd": dir, "mcpServers": []any{}}
		if len(skillDirs) > 0 {
			params["additionalDirectories"] = skillDirs
		}
		listed := false
		collect := func(m Message) error {
			if names, ok := commandNames(m); ok {
				listed, commands = true, append(commands, names...)
			}
			return p.Reject(m)
		}
		if _, err := p.Call(sessionCtx, "session/new", params, collect); err != nil {
			return nil, err
		}
		for wait := time.After(3 * time.Second); len(skillDirs) > 0 && !listed; {
			select {
			case m, ok := <-p.replies:
				if !ok {
					listed = true
					break
				}
				_ = collect(m)
			case <-wait:
				listed = true
			case <-sessionCtx.Done():
				listed = true
			}
		}
	}
	mcpHTTP := false
	if agentCaps, ok := caps["agentCapabilities"].(map[string]any); ok {
		if mcp, ok := agentCaps["mcpCapabilities"].(map[string]any); ok {
			mcpHTTP = mcp["http"] == true
		}
	}
	return map[string]any{"ok": true, "protocol_version": 1, "agent_capabilities": caps["agentCapabilities"], "mcp_http": mcpHTTP, "available_commands": commands,
		"timings_ms": map[string]any{"spawn": spawned.Sub(start).Milliseconds(), "initialize": initialized.Sub(spawned).Milliseconds()}}, nil
}
