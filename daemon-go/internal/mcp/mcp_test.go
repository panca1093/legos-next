package mcp

import (
	"context"
	"encoding/json"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestToolsCallAndErrors(t *testing.T) {
	s := New()
	s.Handle("echo", "echo", `{"type":"object"}`, func(_ context.Context, sess Session, args json.RawMessage) (any, error) {
		if string(args) == `{"bad":true}` {
			return nil, &ToolError{"plan_invalid", "nope"}
		}
		return map[string]any{"agent": sess.AgentID}, nil
	})
	token := s.Issue(Session{AgentID: "agt_1"})
	post := func(token, body string) (int, string) {
		req := httptest.NewRequest("POST", "/mcp", strings.NewReader(body))
		req.Header.Set("Authorization", "Bearer "+token)
		rec := httptest.NewRecorder()
		s.ServeHTTP(rec, req)
		return rec.Code, rec.Body.String()
	}
	if code, _ := post("nope", `{"jsonrpc":"2.0","id":1,"method":"ping"}`); code != 401 {
		t.Fatalf("want 401, got %d", code)
	}
	if _, body := post(token, `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo","arguments":{}}}`); !strings.Contains(body, `agt_1`) {
		t.Fatalf("missing session in result: %s", body)
	}
	if _, body := post(token, `{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"bad":true}}}`); !strings.Contains(body, `"isError":true`) || !strings.Contains(body, "plan_invalid") {
		t.Fatalf("tool error not surfaced: %s", body)
	}
	s.Revoke(token)
	if code, _ := post(token, `{"jsonrpc":"2.0","id":3,"method":"ping"}`); code != 401 {
		t.Fatalf("revoked token still works: %d", code)
	}
}
