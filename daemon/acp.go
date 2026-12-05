package main

import (
	"bufio"
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"time"
)

type rpcMessage struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id,omitempty"`
	Method  string          `json:"method,omitempty"`
	Params  json.RawMessage `json:"params,omitempty"`
	Result  json.RawMessage `json:"result,omitempty"`
	Error   *rpcError       `json:"error,omitempty"`
}

type rpcError struct {
	Code    int    `json:"code"`
	Message string `json:"message"`
}

type peer struct {
	cmd      *exec.Cmd
	input    io.WriteCloser
	output   io.ReadCloser
	stop     context.CancelFunc
	replies  chan rpcMessage
	readDone chan struct{}
	readErr  error
	writeMu  sync.Mutex
	nextID   int
	frame    func(string, rpcMessage, int)
}

func spawn(ctx context.Context, e engine, cwd string, frame func(string, rpcMessage, int)) (*peer, error) {
	runCtx, stop := context.WithCancel(context.WithoutCancel(ctx))
	cmd := exec.CommandContext(runCtx, e.command, e.args...)
	cmd.Dir = cwd
	cmd.WaitDelay = 2 * time.Second
	for _, pair := range os.Environ() {
		if !strings.HasPrefix(pair, "FACTORY_") {
			cmd.Env = append(cmd.Env, pair)
		}
	}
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
	p := &peer{cmd: cmd, input: input, output: stdout, stop: stop, replies: make(chan rpcMessage, 32), readDone: make(chan struct{}), frame: frame}
	go func() {
		defer close(p.readDone)
		defer close(p.replies)
		reader := bufio.NewScanner(stdout)
		reader.Buffer(make([]byte, 64<<10), (16<<20)+1)
		for reader.Scan() {
			var message rpcMessage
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

func raw(value any) json.RawMessage { return json.RawMessage(encode(value)) }

func (p *peer) write(message rpcMessage) error {
	message.JSONRPC = "2.0"
	line := encode(message) + "\n"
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

func (p *peer) call(ctx context.Context, method string, params any, incoming func(rpcMessage) error) (json.RawMessage, error) {
	p.nextID++
	id := strconv.Itoa(p.nextID)
	if err := p.write(rpcMessage{ID: json.RawMessage(id), Method: method, Params: raw(params)}); err != nil {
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
					return nil, fmt.Errorf("%s rejected by engine (ACP %d)", method, msg.Error.Code)
				}
				return msg.Result, nil
			}
		}
	}
}

func (p *peer) reject(msg rpcMessage) error {
	if len(msg.ID) == 0 {
		return nil
	}
	return p.write(rpcMessage{ID: msg.ID, Error: &rpcError{-32601, "Request unsupported by this client"}})
}

func (p *peer) close() {
	p.stop()
	p.input.Close()
	p.output.Close()
	<-p.readDone
	_ = p.cmd.Wait()
}

func (p *peer) initialize(ctx context.Context) (object, error) {
	ctx, cancel := context.WithTimeout(ctx, 12*time.Second)
	defer cancel()
	value, err := p.call(ctx, "initialize", object{
		"protocolVersion": 1, "clientCapabilities": object{}, "clientInfo": object{"name": "legos", "version": version},
	}, p.reject)
	if err != nil {
		return nil, err
	}
	var result object
	if err := json.Unmarshal(value, &result); err != nil {
		return nil, err
	}
	if result["protocolVersion"] != float64(1) {
		return nil, errors.New("engine did not negotiate ACP v1")
	}
	return result, nil
}

func probeEngine(ctx context.Context, e engine) (object, error) {
	start := time.Now()
	p, err := spawn(ctx, e, "", func(string, rpcMessage, int) {})
	if err != nil {
		return nil, err
	}
	defer p.close()
	spawned := time.Now()
	caps, err := p.initialize(ctx)
	if err != nil {
		return nil, err
	}
	mcpHTTP := false
	if agentCaps, ok := caps["agentCapabilities"].(map[string]any); ok {
		if mcp, ok := agentCaps["mcpCapabilities"].(map[string]any); ok {
			mcpHTTP = mcp["http"] == true
		}
	}
	return object{"ok": true, "protocol_version": 1, "agent_capabilities": caps["agentCapabilities"], "mcp_http": mcpHTTP,
		"timings_ms": object{"spawn": spawned.Sub(start).Milliseconds(), "initialize": time.Since(spawned).Milliseconds()}}, nil
}

func (d *daemon) turn(ctx context.Context, e engine, session, agent object) error {
	id, agentID := stringValue(session["id"]), stringValue(agent["id"])
	cwd := filepath.Join(d.root, "sessions", id)
	if treeID := stringValue(session["worktree_id"]); treeID != "" {
		tree, err := d.get("worktrees", treeID)
		if err != nil {
			return err
		}
		cwd = stringValue(tree["path"])
	} else if err := os.MkdirAll(cwd, 0o700); err != nil {
		return err
	}
	history, err := d.messageHistory(id, 0, 12, true)
	if err != nil {
		return err
	}
	var prompt strings.Builder
	prompt.WriteString("Agent: " + stringValue(agent["name"]) + " (" + stringValue(agent["role"]) + ")\n" + stringValue(agent["soul"]) + "\n")
	prompt.WriteString("Work only in the active workspace. Ask for permission before running commands.\n")
	skills, _ := parseList(agent["skills"])
	if len(skills) > 0 {
		prompt.WriteString("Skills: " + strings.Join(skills, ", ") + "\n")
	}
	for _, msg := range history {
		author, _ := msg["author"].(map[string]any)
		for _, part := range msg["parts"].([]any) {
			item, _ := part.(map[string]any)
			if item["type"] == "text" && (author["kind"] == "user" || author["agent_id"] == agentID) {
				prompt.WriteString(fmt.Sprintf("%s: %s\n", author["kind"], item["text"]))
			}
		}
	}
	start := time.Now()
	defer d.span(id, agentID, "turn", start)
	notifyTyping := func(active bool) error {
		return d.transaction(func(tx *sql.Tx) error {
			return emit(tx, "session:"+id, "session.typing", object{"agent_id": agentID, "verb": "responding", "on": active})
		})
	}
	if err := notifyTyping(true); err != nil {
		return err
	}
	defer func() {
		if err := notifyTyping(false); err != nil {
			d.log.Error("record turn status", "error", err)
		}
	}()
	p, err := spawn(ctx, e, cwd, func(direction string, msg rpcMessage, size int) { d.frame(id, direction, msg, size) })
	if err != nil {
		return err
	}
	defer p.close()
	init := time.Now()
	if _, err := p.initialize(ctx); err != nil {
		return err
	}
	d.span(id, agentID, "initialize", init)
	createCtx, cancelCreate := context.WithTimeout(ctx, 25*time.Second)
	params := object{"cwd": cwd, "mcpServers": []object{}}
	if e.key == "claude" {
		params["_meta"] = object{"claudeCode": object{"options": object{
			"allowDangerouslySkipPermissions": false,
			"settings":                        object{"permissions": object{"ask": []string{"Bash", "PowerShell"}}},
		}}}
	}
	result, err := p.call(createCtx, "session/new", params, p.reject)
	cancelCreate()
	if err != nil {
		return err
	}
	var native struct {
		SessionID string `json:"sessionId"`
	}
	if err := json.Unmarshal(result, &native); err != nil || native.SessionID == "" {
		return errors.New("engine did not return a session ID")
	}

	reply := newMessage(id, object{"kind": "agent", "agent_id": agentID}, object{"type": "text", "text": ""})
	var text strings.Builder
	created := false
	messageStart := time.Now()
	tools := map[string]object{}
	permissionCtx, cancelPermissions := context.WithCancel(ctx)
	var permissions sync.WaitGroup
	incoming := func(msg rpcMessage) error {
		switch msg.Method {
		case "session/update":
			var update struct {
				SessionID string `json:"sessionId"`
				Update    object
			}
			if err := json.Unmarshal(msg.Params, &update); err != nil {
				return err
			}
			if update.SessionID != native.SessionID {
				return nil
			}
			switch update.Update["sessionUpdate"] {
			case "agent_message_chunk":
				content, _ := update.Update["content"].(map[string]any)
				delta := stringValue(content["text"])
				if delta == "" {
					return nil
				}
				if !created {
					d.span(id, agentID, "ttft", messageStart)
				}
				return d.transaction(func(tx *sql.Tx) error {
					if !created {
						if err := addMessage(tx, reply); err != nil {
							return err
						}
						created = true
					}
					text.WriteString(delta)
					reply["parts"] = []object{{"type": "text", "text": text.String()}}
					return updateMessage(tx, "message.delta", reply, object{"message_id": reply["id"], "part_index": 0, "append": delta})
				})
			case "tool_call", "tool_call_update":
				u := update.Update
				key := stringValue(u["toolCallId"])
				if key == "" {
					return nil
				}
				return d.transaction(func(tx *sql.Tx) error {
					message, exists := tools[key]
					if !exists {
						message = newMessage(id, object{"kind": "agent", "agent_id": agentID}, object{"type": "tool", "tool_call_id": key})
						tools[key] = message
					}
					part := message["parts"].([]object)[0]
					for _, field := range []string{"kind", "title", "status"} {
						if value := stringValue(u[field]); value != "" {
							part[field] = value
						}
					}
					if !exists {
						return addMessage(tx, message)
					}
					return updateMessage(tx, "message.completed", message, message)
				})
			}
		case "session/request_permission":
			if len(msg.ID) == 0 {
				return nil
			}
			permissions.Add(1)
			go func() {
				defer permissions.Done()
				result := d.requestPermission(permissionCtx, id, agentID, native.SessionID, msg.Params)
				if permissionCtx.Err() == nil {
					_ = p.write(rpcMessage{ID: msg.ID, Result: raw(result)})
				}
			}()
		default:
			return p.reject(msg)
		}
		return nil
	}
	promptResult, err := p.call(ctx, "session/prompt", object{"sessionId": native.SessionID, "prompt": []object{{"type": "text", "text": prompt.String()}}}, incoming)
	if err == nil {
		var outcome struct {
			Reason string `json:"stopReason"`
		}
		if json.Unmarshal(promptResult, &outcome) != nil {
			err = errors.New("invalid ACP turn result")
		} else {
			switch outcome.Reason {
			case "end_turn", "cancelled":
			default:
				err = fmt.Errorf("turn stopped (ACP %q)", outcome.Reason)
			}
		}
	}
	cancelPermissions()
	if ctx.Err() != nil {
		done := make(chan struct{})
		go func() {
			defer close(done)
			_ = p.write(rpcMessage{Method: "session/cancel", Params: raw(object{"sessionId": native.SessionID})})
		}()
		select {
		case <-done:
		case <-time.After(500 * time.Millisecond):
			p.stop()
			<-done
		}
	}
	permissions.Wait()
	if created {
		if completeErr := d.transaction(func(tx *sql.Tx) error {
			return updateMessage(tx, "message.completed", reply, reply)
		}); completeErr != nil && err == nil {
			err = completeErr
		}
	}
	return err
}
