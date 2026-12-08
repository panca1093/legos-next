package handlers

import (
	"context"
	"database/sql"
	"fmt"
	"os/exec"
	"strings"
	"time"
)

func (d *Server) annotateAgents(agents []object) {
	for _, agent := range agents {
		var ready bool
		if engine, ok := d.engine(stringValue(agent["engine_id"])); ok {
			_ = d.db.QueryRow("SELECT EXISTS(SELECT 1 FROM engine_tests WHERE id=? AND passed=1)", engine.ProbeKey()).Scan(&ready)
		}
		agent["ready"] = ready
		work := d.agentPresence(stringValue(agent["id"]))
		agent["status"], agent["doing"] = work.status, work.doing
	}
}

func (d *Server) welcomePrompt(spaceID string) (string, error) {
	prompt := "This is your first conversation with the user. Greet them briefly"
	if spaceID == "" {
		return prompt + " and ask what they want to work on.", nil
	}
	space, err := d.db.Get("spaces", spaceID)
	if err != nil {
		return "", err
	}
	sources, err := d.db.List("sources", spaceID)
	if err != nil {
		return "", err
	}
	var names []string
	for _, source := range sources {
		names = append(names, fmt.Sprintf("%s (%s)", stringValue(source["name"]), stringValue(source["kind"])))
	}
	prompt += ", mention that they chose the space \"" + stringValue(space["name"]) + "\""
	if len(names) > 0 {
		prompt += " with these sources: " + strings.Join(names, ", ")
	}
	return prompt + ", and ask what they want to work on.", nil
}

// welcome starts the agent's first chat turn; it reports false when the agent is not ready for it or already has chat messages.
func (d *Server) welcome(agentID, spaceID, testedEngine string) (bool, error) {
	agent, err := d.db.Get("agents", agentID)
	if err != nil || stringValue(agent["engine_id"]) != testedEngine {
		return false, err
	}
	intro, err := d.welcomePrompt(spaceID)
	if err != nil {
		return false, err
	}
	ch, err := d.agentChat(agentID)
	if err != nil {
		return false, err
	}
	chatID := stringValue(ch["id"])
	d.mu.Lock()
	defer d.mu.Unlock()
	if _, busy := d.turns[chatID]; busy {
		return false, nil
	}
	var messages int
	if err := d.db.QueryRow("SELECT count(*) FROM agent_chat_messages WHERE chat_id=?", chatID).Scan(&messages); err != nil || messages > 0 {
		return false, err
	}
	e, _ := d.engine(testedEngine)
	if !e.ReadOnly {
		return false, nil
	}
	if _, err := exec.LookPath(e.Command); err != nil || d.active[e.ID()] >= 2 || d.ctx.Err() != nil {
		return false, nil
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
		if err := d.agentTurn(ctx, e, ch, agent, intro); err != nil {
			d.log.Warn("welcome turn ended", "chat_id", chatID, "engine", e.Key, "error", err)
			if err := d.transaction(func(tx *sql.Tx) error {
				return addChatMessage(tx, chatMessage(chatID, agentID, object{"kind": "system"}, object{"type": "text", "text": "Engine turn failed. Check the daemon log."}))
			}); err != nil {
				d.log.Error("record failed welcome turn", "error", err)
			}
		}
	}()
	return true, nil
}
