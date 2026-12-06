package acp

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
)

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

func (e Engine) ProbeKey() string {
	if e.Revision == "" {
		return e.ID()
	}
	return e.ID() + "/" + e.Revision
}

var engineKey = regexp.MustCompile(`^[a-z][a-z0-9_-]{0,47}$`)

func LoadEngines(path string) ([]Engine, error) {
	engines := slices.Clone(Presets)
	if path == "" {
		return engines, nil
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	var entries []struct {
		Key     string   `json:"key"`
		Name    string   `json:"name"`
		Command string   `json:"command"`
		Args    []string `json:"args"`
	}
	decoder := json.NewDecoder(file)
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&entries); err != nil {
		return nil, err
	}
	if _, err := decoder.Token(); err != io.EOF || entries == nil {
		return nil, fmt.Errorf("expected one JSON array of custom engines")
	}
	keys := make(map[string]bool, len(engines)+len(entries))
	for _, engine := range engines {
		keys[engine.Key] = true
	}
	for i, entry := range entries {
		if !engineKey.MatchString(entry.Key) || keys[entry.Key] {
			return nil, fmt.Errorf("engine %d must have a unique lowercase key", i+1)
		}
		if strings.TrimSpace(entry.Name) == "" || !filepath.IsAbs(entry.Command) || strings.ContainsRune(entry.Command, 0) {
			return nil, fmt.Errorf("engine %q requires a name and an absolute executable path", entry.Key)
		}
		for _, arg := range entry.Args {
			if strings.ContainsRune(arg, 0) {
				return nil, fmt.Errorf("engine %q has an invalid argument", entry.Key)
			}
		}
		definition, err := json.Marshal(entry)
		if err != nil {
			return nil, err
		}
		engines = append(engines, Engine{
			Key: entry.Key, Name: entry.Name, Command: entry.Command, Args: entry.Args,
			Revision: fmt.Sprintf("%x", sha256.Sum256(definition)),
		})
		keys[entry.Key] = true
	}
	return engines, nil
}
