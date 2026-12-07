package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"

	"factory/internal/acp"
	"factory/internal/chat"
	"factory/internal/mcp"
)

func (d *Server) sessionDirectory(ctx context.Context, session object) (string, error) {
	if treeID := stringValue(session["worktree_id"]); treeID != "" {
		tree, err := d.db.Get("worktrees", treeID)
		if err != nil {
			return "", err
		}
		return worktreeDirectory(ctx, tree)
	}
	cwd := filepath.Join(d.root, "sessions", stringValue(session["id"]))
	return cwd, os.MkdirAll(cwd, 0o700)
}

func (d *Server) turn(ctx context.Context, e acp.Engine, session, agent object) error {
	id, agentID := stringValue(session["id"]), stringValue(agent["id"])
	cwd, err := d.sessionDirectory(ctx, session)
	if err != nil {
		return err
	}
	history, err := d.messageHistory(id, 0, 12, true)
	if err != nil {
		return err
	}
	start := time.Now()
	defer d.span(id, agentID, "turn", start)
	defer d.trackAgent(agentID, id, "working", "Responding in session")()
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
	key := id + "/" + agentID
	live := d.takeLive(key)
	if live != nil && !live.matches(e) {
		live.close()
		live = nil
	}
	reused := live != nil && live.hasPrompt
	if live == nil {
		if live, reused, err = d.startEngine(ctx, e, cwd, id, agentID, &mcp.Session{SessionID: id, SpaceID: stringValue(session["space_id"]), AgentID: agentID, CanLead: agent["can_lead"] == true}, false); err != nil {
			return err
		}
	}
	reused = reused && len(history) > 1
	p, native := live.peer, live.native
	keep := false
	defer func() {
		if keep {
			d.keepLive(key, live)
		} else {
			live.close()
		}
	}()
	if err := live.applySavedModel(ctx, session, agentID); err != nil {
		var p problem
		if !errors.As(err, &p) || p.status != 400 {
			return err
		}
		d.log.Warn("saved model unavailable, using engine default", "session", id, "error", err)
	}
	skills, _ := parseList(agent["skills"])
	prompt := chat.Latest(history)
	notes := d.retrieveNotes(stringValue(session["space_id"]), agentID, prompt)
	if !reused {
		sources, err := d.db.List("sources", stringValue(session["space_id"]))
		if err != nil {
			return err
		}
		prompt = chat.Compose(agentID, stringValue(agent["name"]), stringValue(agent["role"]), stringValue(agent["soul"]), skills, notes, sources, history)
	} else {
		prompt = chat.Memory(notes) + prompt
	}

	author := object{"kind": "agent", "agent_id": agentID}
	var reply object
	var text strings.Builder
	firstChunk := true
	messageStart := time.Now()
	stats := newTurnStats()
	tools := map[string]object{}
	toolOutput := map[string]string{}
	finishReply := func(tx *sql.Tx) error {
		if reply == nil {
			return nil
		}
		if err := updateMessage(tx, "message.completed", reply, reply); err != nil {
			return err
		}
		reply = nil
		text.Reset()
		return nil
	}
	permissionCtx, cancelPermissions := context.WithCancel(ctx)
	var permissions sync.WaitGroup
	incoming := func(msg acp.Message) error {
		switch msg.Method {
		case "session/update":
			var update struct {
				SessionID string `json:"sessionId"`
				Update    object
			}
			if err := json.Unmarshal(msg.Params, &update); err != nil {
				return err
			}
			if update.SessionID != native {
				return nil
			}
			stats.observe(update.Update)
			live.observeModel(update.Update)
			switch update.Update["sessionUpdate"] {
			case "agent_message_chunk":
				content, _ := update.Update["content"].(map[string]any)
				delta := stringValue(content["text"])
				if delta == "" {
					return nil
				}
				if firstChunk {
					d.span(id, agentID, "ttft", messageStart)
					firstChunk = false
				}
				return d.transaction(func(tx *sql.Tx) error {
					if reply == nil {
						reply = newMessage(id, author, object{"type": "text", "text": ""})
						if err := addMessage(tx, reply); err != nil {
							return err
						}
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
				meta := sub(u, "_meta")
				if chunk := stringValue(sub(meta, "terminal_output_delta")["data"]); chunk != "" {
					toolOutput[key] = tail([]byte(toolOutput[key]+chunk), 2048)
					if u["status"] == nil && u["title"] == nil && u["kind"] == nil && tools[key] != nil {
						return nil
					}
				}
				return d.transaction(func(tx *sql.Tx) error {
					message, exists := tools[key]
					if !exists {
						if err := finishReply(tx); err != nil {
							return err
						}
						message = newMessage(id, author, object{"type": "tool", "tool_call_id": key})
						tools[key] = message
					}
					part := message["parts"].([]object)[0]
					for _, field := range []string{"kind", "title", "status"} {
						if value := stringValue(u[field]); value != "" {
							part[field] = value
						}
					}
					if part["status"] == "failed" {
						addFailedToolDetails(part, u, toolOutput[key])
						delete(toolOutput, key)
					} else if part["status"] == "completed" {
						delete(toolOutput, key)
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
				result := stats.timed(func() object {
					return d.requestPermission(permissionCtx, "", id, agentID, live.engineID, live.revision, native, msg.Params)
				})
				if permissionCtx.Err() == nil {
					_ = p.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
				}
			}()
		default:
			return p.Reject(msg)
		}
		return nil
	}
	promptResult, err := p.Call(ctx, "session/prompt", object{"sessionId": native, "prompt": d.promptContent(ctx, prompt, history, reused, live.images)}, incoming)
	callErr := err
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
	keep = err == nil && ctx.Err() == nil
	live.hasPrompt = keep
	if ctx.Err() != nil {
		done := make(chan struct{})
		go func() {
			defer close(done)
			_ = p.Write(acp.Message{Method: "session/cancel", Params: acp.Raw(object{"sessionId": native})})
		}()
		select {
		case <-done:
		case <-time.After(500 * time.Millisecond):
			p.Stop()
			<-done
		}
	}
	permissions.Wait()
	d.recordTurn(stats, live, stringValue(session["space_id"]), id, agentID, "message", promptResult, callErr)
	if reply != nil {
		if completeErr := d.transaction(finishReply); completeErr != nil && err == nil {
			err = completeErr
		}
	}
	return err
}

func addFailedToolDetails(part, update object, streamed string) {
	raw := sub(update, "rawOutput")
	if code, ok := raw["exit_code"].(float64); ok {
		part["exit_code"] = code
	} else if code, ok := sub(sub(update, "_meta"), "terminal_exit")["exit_code"].(float64); ok {
		part["exit_code"] = code
	}
	output := stringValue(raw["stderr"])
	if output == "" {
		output = stringValue(raw["error"])
	}
	if output == "" {
		output = streamed
	}
	if output == "" {
		items, _ := update["content"].([]any)
		for _, item := range items {
			value, _ := item.(map[string]any)
			if text := sub(value, "content"); text["type"] == "text" {
				output = tail([]byte(output+stringValue(text["text"])+"\n"), 2048)
			}
		}
	}
	if output = strings.TrimSpace(strings.ToValidUTF8(tail([]byte(output), 2048), "�")); output != "" {
		part["output"] = output
	}
}

type liveEngine struct {
	peer        *acp.Peer
	native      string
	engineID    string
	revision    string
	idle        *time.Timer
	revoke      func()
	release     func()
	releaseSlot func()
	cost        float64
	skills      []object
	model       modelOptions
	hasPrompt   bool
	images      bool
}

func (l *liveEngine) matches(e acp.Engine) bool {
	return l.engineID == e.ID() && l.revision == e.Revision
}

func (l *liveEngine) close() {
	if l.revoke != nil {
		l.revoke()
	}
	l.peer.Close()
	if l.release != nil {
		l.release()
	}
	if l.releaseSlot != nil {
		l.releaseSlot()
	}
}

const engineIdle = 10 * time.Minute

func (d *Server) takeLive(key string) *liveEngine {
	d.mu.Lock()
	l := d.live[key]
	delete(d.live, key)
	d.mu.Unlock()
	if l == nil {
		return nil
	}
	l.idle.Stop()
	if !l.peer.Alive() {
		l.close()
		return nil
	}
	return l
}

func (d *Server) keepLive(key string, l *liveEngine) {
	d.mu.Lock()
	keep := d.ctx.Err() == nil
	if keep {
		var timer *time.Timer
		timer = time.AfterFunc(engineIdle, func() {
			d.mu.Lock()
			current := d.live[key] == l && l.idle == timer
			if current {
				delete(d.live, key)
			}
			d.mu.Unlock()
			if current {
				l.close()
			}
		})
		l.idle = timer
		d.live[key] = l
		select {
		case d.engineIdleNotice <- struct{}{}:
		default:
		}
	}
	d.mu.Unlock()
	if !keep {
		l.close()
	}
}

func (d *Server) acquireEngineSlot(ctx context.Context) (func(), error) {
	for {
		select {
		case d.engineSlots <- struct{}{}:
			return func() { <-d.engineSlots }, nil
		default:
		}
		d.mu.Lock()
		var idle *liveEngine
		for key, engine := range d.live {
			idle = engine
			delete(d.live, key)
			engine.idle.Stop()
			break
		}
		d.mu.Unlock()
		if idle != nil {
			idle.close()
			continue
		}
		select {
		case d.engineSlots <- struct{}{}:
			return func() { <-d.engineSlots }, nil
		case <-d.engineIdleNotice:
		case <-ctx.Done():
			return nil, ctx.Err()
		}
	}
}

// startEngine spawns an engine session; a non-nil mcpSession gets the factory MCP when the engine supports it. readOnly asks the engine to refuse edits and shell.
func (d *Server) startEngine(ctx context.Context, e acp.Engine, cwd, id, agentID string, mcpSession *mcp.Session, readOnly bool) (*liveEngine, bool, error) {
	refs, err := d.agentSkills(agentID)
	if err != nil {
		return nil, false, err
	}
	return d.startEngineWith(ctx, e, cwd, id, agentID, mcpSession, readOnly, refs)
}

func (d *Server) startEngineWith(ctx context.Context, e acp.Engine, cwd, id, agentID string, mcpSession *mcp.Session, readOnly bool, refs []skillRef) (live *liveEngine, resumed bool, err error) {
	releaseSlot, err := d.acquireEngineSlot(ctx)
	if err != nil {
		return nil, false, err
	}
	defer func() {
		if err != nil {
			releaseSlot()
		}
	}()
	spawn := time.Now()
	if readOnly && e.Key == "codex" {
		e.Env = append(slices.Clone(e.Env), "INITIAL_AGENT_MODE=read-only")
	}
	p, err := acp.Spawn(ctx, e, cwd, func(direction string, msg acp.Message, size int) { d.frame(id, direction, msg, size) })
	if err != nil {
		return nil, false, err
	}
	defer func() {
		if err != nil {
			p.Close()
		}
	}()
	d.span(id, agentID, "spawn", spawn)
	init := time.Now()
	caps, err := p.Initialize(ctx)
	if err != nil {
		return nil, false, err
	}
	d.span(id, agentID, "initialize", init)
	params := object{"cwd": cwd, "mcpServers": []object{}}
	var skills []object
	var delivered []skillRef
	for _, ref := range refs {
		if ref.delivered() {
			delivered = append(delivered, ref)
			skills = append(skills, object{"slug": ref.Slug, "hash": ref.Hash})
		}
	}
	if len(delivered) > 0 {
		params["additionalDirectories"] = d.skillDirs(delivered)
	}
	if e.Key == "claude" {
		rules := object{"ask": []string{"Bash", "PowerShell"}}
		if readOnly {
			// TODO: uncertain — these deny rule names are unverified against claude-agent-acp, verify before prod
			rules = object{"deny": []string{"Edit", "Write", "NotebookEdit", "Bash", "PowerShell"}}
		}
		params["_meta"] = object{"claudeCode": object{"options": object{
			"allowDangerouslySkipPermissions": false,
			"settings":                        object{"permissions": rules},
		}}}
	}
	var revoke func()
	if agentCaps, _ := caps["agentCapabilities"].(map[string]any); mcpSession != nil && d.MCPURL != "" {
		if mcpCaps, _ := agentCaps["mcpCapabilities"].(map[string]any); mcpCaps["http"] == true {
			token := d.mcp.Issue(*mcpSession)
			revoke = func() { d.mcp.Revoke(token) }
			params["mcpServers"] = []object{{"type": "http", "name": "legos", "url": d.MCPURL,
				"headers": []object{{"name": "Authorization", "value": "Bearer " + token}}}}
		}
	}
	defer func() {
		if err != nil && revoke != nil {
			revoke()
		}
	}()
	createCtx, cancelCreate := context.WithTimeout(ctx, 25*time.Second)
	defer cancelCreate()
	sessionKey := agentID
	if mcpSession != nil && mcpSession.IssueID != "" {
		// A issue must not replace the agent's native chat session.
		sessionKey = issueEngineKey(mcpSession.IssueID, agentID) + "/" + e.ID()
	}
	if e.Revision != "" {
		sessionKey += "/" + e.Revision
	}
	var stored string
	agentCaps, _ := caps["agentCapabilities"].(map[string]any)
	sessionsTable := "engine_sessions"
	if strings.HasPrefix(id, "ach_") {
		sessionsTable = "agent_chat_engine_sessions"
	}
	if agentCaps["loadSession"] == true {
		_ = d.db.QueryRow("SELECT native_id FROM "+sessionsTable+" WHERE session_id=? AND agent_id=?", id, sessionKey).Scan(&stored)
	}
	live = &liveEngine{peer: p, engineID: e.ID(), revision: e.Revision, revoke: revoke, releaseSlot: releaseSlot, skills: skills}
	live.images = sub(agentCaps, "promptCapabilities")["image"] == true
	collectSetup := func(msg acp.Message) error {
		if msg.Method == "session/update" {
			var params object
			if json.Unmarshal(msg.Params, &params) == nil {
				live.observeModel(sub(params, "update"))
			}
		}
		return p.Reject(msg)
	}
	if stored != "" {
		params["sessionId"] = stored
		if result, err := p.Call(createCtx, "session/load", params, collectSetup); err == nil {
			live.native, live.hasPrompt = stored, true
			live.readModels(result)
			return live, true, nil
		}
		delete(params, "sessionId")
	}
	result, err := p.Call(createCtx, "session/new", params, collectSetup)
	if err != nil {
		return nil, false, err
	}
	var created struct {
		SessionID string `json:"sessionId"`
	}
	if err := json.Unmarshal(result, &created); err != nil || created.SessionID == "" {
		return nil, false, errors.New("engine did not return a session ID")
	}
	live.native = created.SessionID
	live.readModels(result)
	if strings.HasPrefix(id, "skt_") {
		return live, false, nil
	}
	if _, err := d.db.Exec("INSERT INTO "+sessionsTable+"(session_id,agent_id,native_id) VALUES(?,?,?) ON CONFLICT(session_id,agent_id) DO UPDATE SET native_id=excluded.native_id",
		id, sessionKey, created.SessionID); err != nil {
		return nil, false, err
	}
	return live, false, nil
}
