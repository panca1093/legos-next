package handlers

import (
	"database/sql"
	"maps"
	"slices"
)

type agentWork struct {
	status string
	doing  string
}

func (d *Server) currentAgentWorkLocked(agent string) agentWork {
	current := agentWork{status: "idle"}
	for _, key := range slices.Sorted(maps.Keys(d.agentWork[agent])) {
		work := d.agentWork[agent][key]
		if work.status == "waiting" {
			return work
		}
		current = work
	}
	return current
}

func (d *Server) agentPresence(agent string) agentWork {
	d.agentMu.Lock()
	defer d.agentMu.Unlock()
	return d.currentAgentWorkLocked(agent)
}

func (d *Server) setAgentWork(agent, key string, work agentWork) {
	d.agentMu.Lock()
	defer d.agentMu.Unlock()
	before := d.currentAgentWorkLocked(agent)
	if work.status == "" {
		delete(d.agentWork[agent], key)
		if len(d.agentWork[agent]) == 0 {
			delete(d.agentWork, agent)
		}
	} else {
		if d.agentWork[agent] == nil {
			d.agentWork[agent] = make(map[string]agentWork)
		}
		d.agentWork[agent][key] = work
	}
	after := d.currentAgentWorkLocked(agent)
	if before != after {
		d.writer.Try(func(tx *sql.Tx) error {
			return emit(tx, "node", "agent.status", object{"agent_id": agent, "status": after.status, "doing": after.doing})
		})
	}
}

func (d *Server) trackAgent(agent, key, status, doing string) func() {
	d.setAgentWork(agent, key, agentWork{status, doing})
	return func() { d.setAgentWork(agent, key, agentWork{}) }
}
