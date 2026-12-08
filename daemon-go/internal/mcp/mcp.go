// Package mcp serves the factory MCP tools over HTTP (docs/03-api-spec.md §5). One JSON-RPC response per POST.
package mcp

import (
	"context"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strings"
	"sync"
)

// Session identifies the caller; it comes from the bearer token issued when an ACP session starts.
type Session struct {
	SessionID string // chat session
	SpaceID   string
	AgentID   string
	IssueID   string // empty for chat turns
	CanLead   bool
	AgentChat string // set inside an agent chat; SessionID is then the chat ID
	Origin    string // agent chat message that led to a proposal
}

// ToolError is returned to the agent as an MCP tool error with a REST-style code (plan_invalid, outside_space, …).
type ToolError struct{ Code, Message string }

func (e *ToolError) Error() string { return e.Code + ": " + e.Message }

type ToolFunc func(ctx context.Context, s Session, args json.RawMessage) (any, error)

type tool struct {
	description string
	schema      json.RawMessage
	fn          ToolFunc
}

type Server struct {
	mu     sync.Mutex
	tokens map[string]Session
	tools  map[string]tool
}

func New() *Server { return &Server{tokens: map[string]Session{}, tools: map[string]tool{}} }

// Handle registers a tool; schema is the JSON Schema of its input object.
func (s *Server) Handle(name, description, schema string, fn ToolFunc) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.tools[name] = tool{description: description, schema: json.RawMessage(schema), fn: fn}
}

// Issue returns a bearer token valid until Revoke; callers revoke when the ACP session closes.
func (s *Server) Issue(sess Session) string {
	raw := make([]byte, 24)
	if _, err := rand.Read(raw); err != nil {
		panic(err)
	}
	token := base64.RawURLEncoding.EncodeToString(raw)
	s.mu.Lock()
	s.tokens[token] = sess
	s.mu.Unlock()
	return token
}

func (s *Server) Revoke(token string) {
	s.mu.Lock()
	delete(s.tokens, token)
	s.mu.Unlock()
}

type rpc struct {
	ID     json.RawMessage `json:"id,omitempty"`
	Method string          `json:"method"`
	Params json.RawMessage `json:"params,omitempty"`
}

func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	token, _ := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
	s.mu.Lock()
	sess, ok := s.tokens[token]
	s.mu.Unlock()
	if !ok {
		http.Error(w, "unauthenticated", http.StatusUnauthorized)
		return
	}
	if r.Method != http.MethodPost {
		w.Header().Set("Allow", "POST")
		http.Error(w, "POST only", http.StatusMethodNotAllowed)
		return
	}
	data, err := io.ReadAll(http.MaxBytesReader(w, r.Body, 1<<20))
	var req rpc
	if err != nil || json.Unmarshal(data, &req) != nil {
		http.Error(w, "invalid JSON-RPC", http.StatusBadRequest)
		return
	}
	if len(req.ID) == 0 {
		w.WriteHeader(http.StatusAccepted)
		return
	}
	reply := func(result any, rpcErr map[string]any) {
		out := map[string]any{"jsonrpc": "2.0", "id": req.ID}
		if rpcErr != nil {
			out["error"] = rpcErr
		} else {
			out["result"] = result
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(out)
	}
	switch req.Method {
	case "initialize":
		reply(map[string]any{"protocolVersion": "2025-03-26", "capabilities": map[string]any{"tools": map[string]any{}},
			"serverInfo": map[string]any{"name": "legos-factory", "version": "0.2.0"}}, nil)
	case "ping":
		reply(map[string]any{}, nil)
	case "tools/list":
		s.mu.Lock()
		list := []map[string]any{}
		for name, t := range s.tools {
			list = append(list, map[string]any{"name": name, "description": t.description, "inputSchema": t.schema})
		}
		s.mu.Unlock()
		reply(map[string]any{"tools": list}, nil)
	case "tools/call":
		var call struct {
			Name      string          `json:"name"`
			Arguments json.RawMessage `json:"arguments"`
		}
		if json.Unmarshal(req.Params, &call) != nil {
			reply(nil, map[string]any{"code": -32602, "message": "invalid params"})
			return
		}
		s.mu.Lock()
		t, found := s.tools[call.Name]
		s.mu.Unlock()
		if !found {
			reply(nil, map[string]any{"code": -32602, "message": "unknown tool " + call.Name})
			return
		}
		result, err := t.fn(r.Context(), sess, call.Arguments)
		var toolErr *ToolError
		switch {
		case errors.As(err, &toolErr):
			reply(map[string]any{"isError": true, "content": []map[string]any{{"type": "text", "text": toolErr.Error()}}}, nil)
		case err != nil:
			reply(nil, map[string]any{"code": -32603, "message": "internal error"})
		default:
			text, _ := json.Marshal(result)
			reply(map[string]any{"content": []map[string]any{{"type": "text", "text": string(text)}}}, nil)
		}
	default:
		reply(nil, map[string]any{"code": -32601, "message": "method not found"})
	}
}
