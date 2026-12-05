package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"factory/internal/acp"
	"factory/internal/chat"
)

func (d *Server) turn(ctx context.Context, e acp.Engine, session, agent object) error {
	id, agentID := stringValue(session["id"]), stringValue(agent["id"])
	cwd := filepath.Join(d.root, "sessions", id)
	if treeID := stringValue(session["worktree_id"]); treeID != "" {
		tree, err := d.db.Get("worktrees", treeID)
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
	skills, _ := parseList(agent["skills"])
	prompt := chat.Compose(agentID, stringValue(agent["name"]), stringValue(agent["role"]), stringValue(agent["soul"]), skills, history)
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
	p, err := acp.Spawn(ctx, e, cwd, func(direction string, msg acp.Message, size int) { d.frame(id, direction, msg, size) })
	if err != nil {
		return err
	}
	defer p.Close()
	init := time.Now()
	if _, err := p.Initialize(ctx); err != nil {
		return err
	}
	d.span(id, agentID, "initialize", init)
	createCtx, cancelCreate := context.WithTimeout(ctx, 25*time.Second)
	params := object{"cwd": cwd, "mcpServers": []object{}}
	if e.Key == "claude" {
		params["_meta"] = object{"claudeCode": object{"options": object{
			"allowDangerouslySkipPermissions": false,
			"settings":                        object{"permissions": object{"ask": []string{"Bash", "PowerShell"}}},
		}}}
	}
	result, err := p.Call(createCtx, "session/new", params, p.Reject)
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
					_ = p.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
				}
			}()
		default:
			return p.Reject(msg)
		}
		return nil
	}
	promptResult, err := p.Call(ctx, "session/prompt", object{"sessionId": native.SessionID, "prompt": []object{{"type": "text", "text": prompt}}}, incoming)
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
			_ = p.Write(acp.Message{Method: "session/cancel", Params: acp.Raw(object{"sessionId": native.SessionID})})
		}()
		select {
		case <-done:
		case <-time.After(500 * time.Millisecond):
			p.Stop()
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
