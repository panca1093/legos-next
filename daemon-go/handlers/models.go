package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"time"

	"factory/internal/mcp"
)

type modelOptions struct {
	configID string
	current  string
	items    []object
}

func modelItems(raw any, idKey string) []object {
	items, _ := raw.([]any)
	result := []object{}
	for _, item := range items {
		value, _ := item.(map[string]any)
		if id := stringValue(value[idKey]); id != "" {
			result = append(result, object{"id": id, "name": value["name"]})
		} else if group, ok := value["options"].([]any); ok {
			result = append(result, modelItems(group, idKey)...)
		}
	}
	return result
}

func (live *liveEngine) observeModel(value object) {
	options, _ := value["configOptions"].([]any)
	for _, item := range options {
		config, _ := item.(map[string]any)
		if config["category"] == "model" && config["type"] == "select" {
			live.model = modelOptions{stringValue(config["id"]), stringValue(config["currentValue"]), modelItems(config["options"], "value")}
			return
		}
	}
	if models := sub(value, "models"); models != nil && live.model.configID == "" {
		live.model = modelOptions{"", stringValue(models["currentModelId"]), modelItems(models["availableModels"], "modelId")}
	}
}

func (live *liveEngine) readModels(raw json.RawMessage) {
	var value object
	if json.Unmarshal(raw, &value) == nil {
		live.observeModel(value)
	}
}

func (live *liveEngine) selectModel(ctx context.Context, id string) error {
	if live.model.current == id {
		return nil
	}
	if !slices.ContainsFunc(live.model.items, func(item object) bool { return item["id"] == id }) {
		return bad("Choose a model advertised by the engine")
	}
	method := "session/set_model"
	input := object{"sessionId": live.native, "modelId": id}
	if live.model.configID != "" {
		method = "session/set_config_option"
		input = object{"sessionId": live.native, "configId": live.model.configID, "value": id}
	}
	result, err := live.peer.Call(ctx, method, input, live.peer.Reject)
	if err != nil {
		return fmt.Errorf("set model: %w", err)
	}
	live.model.current = id
	live.readModels(result)
	if live.model.current != id {
		return conflict("The engine did not select the requested model")
	}
	return nil
}

func (live *liveEngine) applySavedModel(ctx context.Context, session object, agent string) error {
	if saved := sub(session, "model"); saved["engine_id"] == live.engineID && saved["agent_id"] == agent {
		return live.selectModel(ctx, stringValue(saved["id"]))
	}
	return nil
}

func (d *Server) chatModel(w http.ResponseWriter, r *http.Request, _ string) error {
	var wanted string
	if r.Method == http.MethodPost {
		input, err := body(w, r)
		if err != nil {
			return err
		}
		wanted = stringValue(input["model_id"])
		if wanted == "" {
			return bad("model_id is required")
		}
	}
	direct := r.PathValue("agent_id") != ""
	d.mu.Lock()
	session, table, agentID, err := d.modelChat(r, direct)
	if err != nil {
		d.mu.Unlock()
		return err
	}
	id := stringValue(session["id"])
	ctx, cancel := context.WithTimeout(d.ctx, 45*time.Second)
	defer cancel()
	defer context.AfterFunc(r.Context(), cancel)()
	if d.turns[id] != nil || d.ctx.Err() != nil {
		d.mu.Unlock()
		return conflict("Wait for the current turn to finish before changing models")
	}
	d.turns[id] = cancel
	d.workers.Add(1)
	d.mu.Unlock()
	defer func() {
		d.mu.Lock()
		delete(d.turns, id)
		d.mu.Unlock()
		d.workers.Done()
	}()
	agent, err := d.db.Get("agents", agentID)
	if err != nil {
		return err
	}
	e, ok := d.engine(stringValue(agent["engine_id"]))
	if !ok || (direct && !e.ReadOnly) {
		return conflict("This engine is unavailable for the chat")
	}
	key := id + "/" + agentID
	mcpSession := &mcp.Session{SessionID: id, AgentID: agentID, SpaceID: stringValue(session["space_id"]), CanLead: agent["can_lead"] == true}
	var cwd string
	if direct {
		key = agentLiveKey(agentID)
		mcpSession = &mcp.Session{SessionID: id, AgentID: agentID, AgentChat: id}
		cwd = filepath.Join(d.root, "agent-chats", id)
		err = os.MkdirAll(cwd, 0o700)
	} else {
		cwd, err = d.sessionDirectory(ctx, session)
	}
	if err != nil {
		return err
	}
	live := d.takeLive(key)
	if live != nil && !live.matches(e) {
		live.close()
		live = nil
	}
	if live == nil {
		live, _, err = d.startEngine(ctx, e, cwd, id, agentID, mcpSession, direct)
		if err != nil {
			return problem{502, "engine_error", err.Error()}
		}
	}
	defer func() {
		if ctx.Err() != nil {
			live.close()
		} else {
			d.keepLive(key, live)
		}
	}()
	if wanted == "" {
		if err := live.applySavedModel(ctx, session, agentID); err != nil {
			return err
		}
	} else {
		if err := live.selectModel(ctx, wanted); err != nil {
			return err
		}
		model := object{"id": wanted, "engine_id": e.ID(), "agent_id": agentID}
		if _, err := d.db.Exec("UPDATE "+table+" SET data=json_set(data,'$.model',json(?)) WHERE id=?", encode(model), id); err != nil {
			return err
		}
	}
	reply(w, 200, object{"current_model_id": live.model.current, "items": live.model.items})
	return nil
}

func (d *Server) modelChat(r *http.Request, direct bool) (session object, table, agent string, err error) {
	if direct {
		agent = r.PathValue("agent_id")
		session, err = d.agentChat(agent)
		return session, "agent_chats", agent, err
	}
	session, err = d.db.Get("sessions", r.PathValue("session_id"))
	return session, "sessions", stringValue(session["lead_agent_id"]), err
}
