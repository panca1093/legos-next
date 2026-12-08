package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"time"

	"factory/internal/acp"
	"factory/internal/chat"
	"factory/internal/mcp"
	"factory/internal/store"
)

var slashCommand = regexp.MustCompile(`^/[a-z]+(\s|$)`)

func agentLiveKey(agentID string) string { return "agentchat/" + agentID }

func (d *Server) initAgentChat() {
	schema := strings.Replace(proposeSchema, `"required":["title","checks","issues"],"properties":{`,
		`"required":["space_id","session_id","title","checks","issues"],"properties":{"space_id":{"type":"string"},"session_id":{"type":"string"},`, 1)
	d.mcp.Handle("agent_goal_propose", "Propose a goal into a space session chat you choose; the user starts it there. Only available in an agent chat.", schema, d.agentGoalPropose)
}

func (d *Server) registerAgentChat(handle func(pattern string, auth bool, next endpoint)) {
	handle("GET /agents/{agent_id}/chat", true, func(w http.ResponseWriter, r *http.Request, _ string) error {
		ch, err := d.agentChat(r.PathValue("agent_id"))
		if err == nil {
			reply(w, 200, ch)
		}
		return err
	})
	handle("GET /agents/{agent_id}/chat/messages", true, d.agentChatMessages)
	handle("POST /agents/{agent_id}/chat/messages", true, d.sendAgentChatMessage)
	handle("GET /agents/{agent_id}/chat/model", true, d.chatModel)
	handle("POST /agents/{agent_id}/chat/model", true, d.chatModel)
}

func (d *Server) agentChat(agentID string) (object, error) {
	if _, err := d.db.Get("agents", agentID); err != nil {
		return nil, err
	}
	id := newID("ach")
	value := object{"id": id, "agent_id": agentID, "created_at": timestamp()}
	if _, err := d.db.Exec("INSERT INTO agent_chats(id,agent_id,data) VALUES(?,?,?) ON CONFLICT(agent_id) DO NOTHING", id, agentID, encode(value)); err != nil {
		return nil, err
	}
	return store.ReadObject(d.db.QueryRow("SELECT data FROM agent_chats WHERE agent_id=?", agentID))
}

func chatMessage(chatID, agentID string, author object, parts ...object) object {
	return object{"id": newID("msg"), "chat_id": chatID, "agent_id": agentID, "created_at": timestamp(), "author": author, "parts": parts}
}

func addChatMessage(tx *sql.Tx, message object) error {
	result, err := tx.Exec("INSERT INTO agent_chat_messages(id,chat_id,data) VALUES(?,?,?)", message["id"], message["chat_id"], "{}")
	if err != nil {
		return err
	}
	if message["seq"], err = result.LastInsertId(); err != nil {
		return err
	}
	return updateChatMessage(tx, "message.created", message, message)
}

func updateChatMessage(tx *sql.Tx, kind string, message, data object) error {
	if _, err := tx.Exec("UPDATE agent_chat_messages SET data=? WHERE id=?", encode(message), message["id"]); err != nil {
		return err
	}
	return emit(tx, "agent:"+stringValue(message["agent_id"]), kind, data)
}

func (d *Server) chatHistory(chatID string, after, limit int64, newest bool) ([]object, error) {
	order := " ASC"
	if newest {
		order = " DESC"
	}
	rows, err := d.db.Query("SELECT data FROM agent_chat_messages WHERE chat_id=? AND seq>? ORDER BY seq"+order+" LIMIT ?", chatID, after, limit)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	messages := []object{}
	for rows.Next() {
		msg, err := store.ReadObject(rows)
		if err != nil {
			return nil, err
		}
		messages = append(messages, msg)
	}
	if newest {
		slices.Reverse(messages)
	}
	return messages, rows.Err()
}

func (d *Server) agentChatMessages(w http.ResponseWriter, r *http.Request, _ string) error {
	ch, err := d.agentChat(r.PathValue("agent_id"))
	if err != nil {
		return err
	}
	after, limit := int64(0), int64(50)
	for key, value := range map[string]*int64{"after_seq": &after, "limit": &limit} {
		if raw := r.URL.Query().Get(key); raw != "" {
			n, err := strconv.ParseInt(raw, 10, 64)
			if err != nil || n < 0 {
				return bad(key + " must be a nonnegative integer")
			}
			*value = n
		}
	}
	if limit < 1 || limit > 200 {
		return bad("limit must be between 1 and 200")
	}
	items, err := d.chatHistory(stringValue(ch["id"]), after, limit, r.URL.Query().Get("latest") == "true")
	if err != nil {
		return err
	}
	reply(w, 200, object{"items": items, "next_cursor": nil})
	return nil
}

// agentCommand runs with d.mu held; the returned func, if any, must run after d.mu is released.
func (d *Server) agentCommand(chatID string, agent object, text string) (string, func(), error) {
	fields := strings.Fields(text)
	agentID := stringValue(agent["id"])
	switch fields[0] {
	case "/soul":
		if soul := stringValue(agent["soul"]); soul != "" {
			return soul, nil, nil
		}
		return "No soul is set for this agent.", nil, nil
	case "/skills":
		skills, _ := parseList(agent["skills"])
		if len(skills) == 0 {
			return "No skills are set for this agent.", nil, nil
		}
		return strings.Join(skills, ", "), nil, nil
	case "/memory":
		return d.agentMemoryList(agentID), nil, nil
	case "/engine":
		current := stringValue(agent["engine_id"])
		if len(fields) == 1 {
			return d.engineLine(current), nil, nil
		}
		next, ok := d.engine(fields[1])
		if !ok {
			return "Unknown engine " + fields[1] + ".", nil, nil
		}
		if _, busy := d.turns[chatID]; busy {
			return "", nil, conflict("A turn is already running in this chat")
		}
		value, err := d.db.Get("agents", agentID)
		if err != nil {
			return "", nil, err
		}
		value["engine_id"] = next.ID()
		updated, err := d.agentInput(value)
		if err != nil {
			return "", nil, err
		}
		updated["id"] = agentID
		for _, key := range []string{"created_at", "status"} {
			if value[key] != nil {
				updated[key] = value[key]
			}
		}
		if _, err := d.db.Exec("UPDATE agents SET data=? WHERE id=?", encode(updated), agentID); err != nil {
			return "", nil, err
		}
		cleanup := func() {}
		if l := d.live[agentLiveKey(agentID)]; l != nil {
			delete(d.live, agentLiveKey(agentID))
			l.idle.Stop()
			cleanup = l.close
		}
		return "Engine set to " + d.engineLine(next.ID()), cleanup, nil
	}
	return "Commands: /soul, /skills, /memory, /engine [engine_id]", nil, nil
}

func (d *Server) engineLine(id string) string {
	e, ok := d.engine(id)
	if !ok {
		return id + " (not registered)"
	}
	return fmt.Sprintf("%s (installed: %t)", id, e.API()["installed"])
}

func (d *Server) sendAgentChatMessage(w http.ResponseWriter, r *http.Request, device string) error {
	text, attachments, signature, err := chatMessageInput(w, r)
	if err != nil {
		return err
	}
	key := r.Header.Get("Idempotency-Key")
	if strings.TrimSpace(key) == "" || len(key) > 128 {
		return bad("Expected an Idempotency-Key")
	}
	ch, err := d.agentChat(r.PathValue("agent_id"))
	if err != nil {
		return err
	}
	chatID, agentID := stringValue(ch["id"]), stringValue(ch["agent_id"])
	var cleanup func()
	defer func() {
		if cleanup != nil {
			cleanup()
		}
	}()
	d.mu.Lock()
	defer d.mu.Unlock()
	var priorText, priorResponse string
	err = d.db.QueryRow("SELECT text,response FROM agent_chat_idempotency WHERE chat_id=? AND device_id=? AND key=? AND created_at>=?",
		chatID, device, key, time.Now().Add(-24*time.Hour).Unix()).Scan(&priorText, &priorResponse)
	if err == nil {
		if priorText != signature {
			return problem{409, "idempotency_conflict", "This Idempotency-Key belongs to a different message"}
		}
		reply(w, 202, json.RawMessage(priorResponse))
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	agent, err := d.db.Get("agents", agentID)
	if err != nil {
		return err
	}
	record := func(response object, messages ...object) error {
		cleanup, err := d.writeAttachments(messages[0], attachments)
		if err != nil {
			return err
		}
		err = d.transaction(func(tx *sql.Tx) error {
			for _, message := range messages {
				if err := addChatMessage(tx, message); err != nil {
					return err
				}
			}
			_, err := tx.Exec("INSERT INTO agent_chat_idempotency(chat_id,device_id,key,text,response,created_at) VALUES(?,?,?,?,?,?) "+
				"ON CONFLICT(chat_id,device_id,key) DO UPDATE SET text=excluded.text,response=excluded.response,created_at=excluded.created_at",
				chatID, device, key, signature, encode(response), time.Now().Unix())
			return err
		})
		if err != nil {
			cleanup()
		}
		return err
	}
	userMessage := chatMessage(chatID, agentID, object{"kind": "user", "device_id": device}, object{"type": "text", "text": text})
	if len(attachments) == 0 && slashCommand.MatchString(text) {
		answer, after, err := d.agentCommand(chatID, agent, strings.TrimSpace(text))
		if err != nil {
			return err
		}
		cleanup = after
		response := object{"message": userMessage, "routed_to": []string{}, "answered_card": nil}
		if err := record(response, userMessage, chatMessage(chatID, agentID, object{"kind": "system"}, object{"type": "text", "text": answer})); err != nil {
			return err
		}
		reply(w, 202, response)
		return nil
	}
	if _, ok := d.turns[chatID]; ok {
		return conflict("A turn is already running in this chat")
	}
	e, ok := d.engine(stringValue(agent["engine_id"]))
	if !ok {
		return problem{502, "engine_error", "The agent's engine is not registered"}
	}
	if !e.ReadOnly {
		return problem{422, "engine_unsupported", e.Name + " has no read-only mode, so it cannot back an agent chat"}
	}
	if d.active[e.ID()] >= 2 {
		return problem{429, "rate_limited", "All slots for this engine are busy"}
	}
	if _, err := exec.LookPath(e.Command); err != nil {
		return problem{502, "engine_error", "The selected engine executable is missing"}
	}
	if d.ctx.Err() != nil {
		return problem{503, "shutting_down", "Daemon is shutting down"}
	}
	response := object{"message": userMessage, "routed_to": []string{agentID}, "answered_card": nil}
	if err := record(response, userMessage); err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(d.ctx, 15*time.Minute)
	d.turns[chatID] = cancel
	d.active[e.ID()]++
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		defer cancel()
		defer func() {
			d.mu.Lock()
			delete(d.turns, chatID)
			d.active[e.ID()]--
			d.mu.Unlock()
		}()
		if err := d.agentTurn(ctx, e, ch, agent); err != nil {
			d.log.Warn("agent chat turn ended", "chat_id", chatID, "engine", e.Key, "error", err)
			note := "Engine turn failed. Check the daemon log."
			if ctx.Err() != nil {
				note = "Engine turn stopped."
			}
			if err := d.transaction(func(tx *sql.Tx) error {
				return addChatMessage(tx, chatMessage(chatID, agentID, object{"kind": "system"}, object{"type": "text", "text": note}))
			}); err != nil {
				d.log.Error("record failed agent chat turn", "error", err)
			}
		}
	}()
	reply(w, 202, response)
	return nil
}

func agentChatPrompt(agent object, e acp.Engine, history []object, tools bool) string {
	var prompt strings.Builder
	prompt.WriteString("Agent: " + stringValue(agent["name"]) + " (" + stringValue(agent["role"]) + ")\n" + stringValue(agent["soul"]) + "\n")
	if skills, _ := parseList(agent["skills"]); len(skills) > 0 {
		prompt.WriteString("Skills: " + strings.Join(skills, ", ") + "\n")
	}
	prompt.WriteString("Engine: " + e.ID() + " (" + fmt.Sprint(e.API()["status"]) + ")\n")
	prompt.WriteString("This is a standing 1:1 chat with the user. Do not edit files or run commands; you cannot start work from here.\n")
	if tools {
		prompt.WriteString("To hand work off, call agent_goal_propose with the space and session chat the user picked; the user starts it there.\n")
	}
	for _, msg := range history {
		author, _ := msg["author"].(map[string]any)
		for _, part := range msg["parts"].([]any) {
			if item, _ := part.(map[string]any); item["type"] == "text" && (author["kind"] == "user" || author["kind"] == "agent") {
				prompt.WriteString(fmt.Sprintf("%s: %s\n", author["kind"], item["text"]))
			}
		}
	}
	return prompt.String()
}

// agentTurn runs one prompt in the agent's read-only engine session; there is never a worktree and permission requests are denied.
func (d *Server) agentTurn(ctx context.Context, e acp.Engine, ch, agent object, intro ...string) error {
	chatID, agentID := stringValue(ch["id"]), stringValue(agent["id"])
	cwd := filepath.Join(d.root, "agent-chats", chatID)
	if err := os.MkdirAll(cwd, 0o700); err != nil {
		return err
	}
	history, err := d.chatHistory(chatID, 0, 12, true)
	if err != nil {
		return err
	}
	start := time.Now()
	defer d.span(chatID, agentID, "turn", start)
	defer d.trackAgent(agentID, chatID, "working", "Responding in agent chat")()
	key := agentLiveKey(agentID)
	live := d.takeLive(key)
	if live != nil && !live.matches(e) {
		live.close()
		live = nil
	}
	reused := live != nil && live.hasPrompt
	if live == nil {
		session := &mcp.Session{SessionID: chatID, AgentID: agentID, AgentChat: chatID}
		if live, reused, err = d.startEngine(ctx, e, cwd, chatID, agentID, session, true); err != nil {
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
	if err := live.applySavedModel(ctx, ch, agentID); err != nil {
		return err
	}
	prompt := chat.Latest(history)
	if !reused || len(intro) > 0 {
		prompt = agentChatPrompt(agent, e, history, e.ReadOnly) + strings.Join(intro, "\n")
	}
	stats := newTurnStats()
	message := chatMessage(chatID, agentID, object{"kind": "agent", "agent_id": agentID}, object{"type": "text", "text": ""})
	var text strings.Builder
	created := false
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
			if update.SessionID == native {
				stats.observe(update.Update)
				live.observeModel(update.Update)
			}
			if update.SessionID != native || update.Update["sessionUpdate"] != "agent_message_chunk" {
				return nil
			}
			content, _ := update.Update["content"].(map[string]any)
			delta := stringValue(content["text"])
			if delta == "" {
				return nil
			}
			return d.transaction(func(tx *sql.Tx) error {
				if !created {
					if err := addChatMessage(tx, message); err != nil {
						return err
					}
					created = true
				}
				text.WriteString(delta)
				message["parts"] = []object{{"type": "text", "text": text.String()}}
				return updateChatMessage(tx, "message.delta", message, object{"message_id": message["id"], "part_index": 0, "append": delta})
			})
		case "session/request_permission":
			if len(msg.ID) == 0 {
				return nil
			}
			var request struct {
				Options []struct {
					ID   string `json:"optionId"`
					Kind string `json:"kind"`
				} `json:"options"`
			}
			result := object{"outcome": object{"outcome": "cancelled"}}
			if json.Unmarshal(msg.Params, &request) == nil {
				for _, option := range request.Options {
					if strings.HasPrefix(option.Kind, "reject") {
						result = object{"outcome": object{"outcome": "selected", "optionId": option.ID}}
						break
					}
				}
			}
			return p.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
		default:
			return p.Reject(msg)
		}
	}
	promptResult, err := p.Call(ctx, "session/prompt", object{"sessionId": native, "prompt": d.promptContent(ctx, prompt, history, reused, live.images)}, incoming)
	d.recordTurn(stats, live, "", chatID, agentID, "chat", promptResult, err)
	if err == nil {
		var outcome struct {
			Reason string `json:"stopReason"`
		}
		if json.Unmarshal(promptResult, &outcome) != nil {
			err = errors.New("invalid ACP turn result")
		} else if outcome.Reason != "end_turn" && outcome.Reason != "cancelled" {
			err = fmt.Errorf("turn stopped (ACP %q)", outcome.Reason)
		}
	}
	keep = err == nil && ctx.Err() == nil
	live.hasPrompt = keep
	if created {
		if completeErr := d.transaction(func(tx *sql.Tx) error {
			return updateChatMessage(tx, "message.completed", message, message)
		}); completeErr != nil && err == nil {
			err = completeErr
		}
	}
	return err
}

func (d *Server) agentGoalPropose(ctx context.Context, s mcp.Session, args json.RawMessage) (any, error) {
	if s.AgentChat == "" {
		return nil, &mcp.ToolError{Code: "forbidden", Message: "agent_goal_propose is only available in an agent chat"}
	}
	var in struct {
		SpaceID   string `json:"space_id"`
		SessionID string `json:"session_id"`
	}
	if err := json.Unmarshal(args, &in); err != nil {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "invalid agent_goal_propose input"}
	}
	space, err := d.db.Get("spaces", in.SpaceID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, &mcp.ToolError{Code: "not_found", Message: "space not found"}
	}
	if err != nil {
		return nil, err
	}
	agent, err := d.db.Get("agents", s.AgentID)
	if err != nil {
		return nil, err
	}
	if space["archived_at"] != nil || !agentAllowed(space, agent) {
		return nil, &mcp.ToolError{Code: "forbidden", Message: "this agent is not allowed in that space"}
	}
	session, err := d.db.Get("sessions", in.SessionID)
	if errors.Is(err, sql.ErrNoRows) || err == nil && session["space_id"] != in.SpaceID {
		return nil, &mcp.ToolError{Code: "outside_space", Message: "session_id is not a session chat of that space"}
	}
	if err != nil {
		return nil, err
	}
	var origin string
	_ = d.db.QueryRow("SELECT id FROM agent_chat_messages WHERE chat_id=? AND json_extract(data,'$.author.kind')='user' ORDER BY seq DESC LIMIT 1", s.AgentChat).Scan(&origin)
	return d.proposeGoal(ctx, mcp.Session{SessionID: in.SessionID, SpaceID: in.SpaceID, AgentID: s.AgentID, CanLead: agent["can_lead"] == true, Origin: origin}, args)
}
