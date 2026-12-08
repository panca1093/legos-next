package handlers

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"factory/internal/mcp"
)

// fakeScript points the fake engine at a script (see testdata/fakeengine/script.go) for this test.
func fakeScript(t *testing.T, script any) {
	t.Helper()
	path := filepath.Join(t.TempDir(), "script.json")
	if err := os.WriteFile(path, []byte(encode(script)), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("LEGOS_FAKE_SCRIPT", path)
}

func TestScriptedEngineCallsFactoryMCP(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"mcp": "echo", "args": object{"x": 1}}, {"text": " done"}}}})
	d, call := newAPI(t)
	d.mcp.Handle("echo", "echo", `{"type":"object"}`, func(_ context.Context, s mcp.Session, args json.RawMessage) (any, error) {
		return object{"agent": s.AgentID, "args": json.RawMessage(args)}, nil
	})
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	url := "/sessions/" + stringValue(session["id"])
	call("POST", url+"/messages", object{"text": "go"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "MCP ok") && strings.Contains(encode(call("GET", url+"/messages", nil, 200)), stringValue(agent["id"]))
	})
}
