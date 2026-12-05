package acp

import "os/exec"

const Version = "0.2.0"

type Engine struct {
	Key, Name, Command string
	Args               []string
	Env                []string
	Revision           string
	ReadOnly           bool // the engine can enforce a read-only session (docs/02-architecture.md §5.4)
}

func (e Engine) ID() string { return "eng_" + e.Key }

func (e Engine) API() map[string]any {
	_, err := exec.LookPath(e.Command)
	status := "ready"
	if err != nil {
		status = "missing"
	}
	args := append([]string{}, e.Args...)
	return map[string]any{"id": e.ID(), "key": e.Key, "name": e.Name, "driver": "acp", "command": e.Command, "args": args, "max_processes": 2, "status": status, "installed": err == nil, "custom": e.Revision != "", "capabilities": map[string]any{"read_only_mode": e.ReadOnly}}
}

var Presets = []Engine{
	{Key: "claude", Name: "Claude Code", Command: "claude-agent-acp", ReadOnly: true},
	{Key: "codex", Name: "Codex", Command: "codex-acp", ReadOnly: true},
	{Key: "antigravity", Name: "Antigravity", Command: "agy", Args: []string{"acp", "--process-per-session"}},
}
