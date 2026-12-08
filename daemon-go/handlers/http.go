package handlers

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"

	"factory/internal/acp"
	"go.laravel.com/routing"
)

type problem struct {
	status int
	code   string
	detail string
}

func (p problem) Error() string { return p.detail }

func bad(detail string) error      { return problem{400, "validation_failed", detail} }
func conflict(detail string) error { return problem{409, "invalid_transition", detail} }

func reply(w http.ResponseWriter, status int, value any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	if value != nil {
		fmt.Fprintln(w, encode(value))
	}
}

func (d *Server) failure(w http.ResponseWriter, err error) {
	var p problem
	switch {
	case errors.As(err, &p):
	case errors.Is(err, sql.ErrNoRows):
		p = problem{404, "not_found", "Resource not found"}
	default:
		d.log.Error("API request failed", "error", err)
		p = problem{500, "internal_error", "Internal daemon error"}
	}
	w.Header().Set("Content-Type", "application/problem+json")
	w.WriteHeader(p.status)
	fmt.Fprintln(w, encode(object{"type": "about:blank", "status": p.status, "title": http.StatusText(p.status), "code": p.code, "detail": p.detail}))
}

func body(w http.ResponseWriter, r *http.Request) (object, error) {
	return bodyWithLimit(w, r, 128<<10)
}

func bodyWithLimit(w http.ResponseWriter, r *http.Request, limit int64) (object, error) {
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, limit))
	var input object
	if err := decoder.Decode(&input); err != nil {
		var oversized *http.MaxBytesError
		if errors.As(err, &oversized) {
			return nil, problem{413, "payload_too_large", "The request is too large"}
		}
		return nil, bad("Expected a JSON object")
	}
	if input == nil {
		return nil, bad("Expected a JSON object")
	}
	if _, err := decoder.Token(); err != io.EOF {
		return nil, bad("Expected one JSON object")
	}
	return input, nil
}

type endpoint func(http.ResponseWriter, *http.Request, string) error

func (d *Server) Register(router *routing.Router) {
	handle := func(pattern string, auth bool, next endpoint) {
		method, path, _ := strings.Cut(pattern, " ")
		router.Handle(method+" /api/v1"+path, http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			device := ""
			if auth {
				var err error
				device, err = d.authenticate(r)
				if err != nil {
					d.failure(w, err)
					return
				}
			}
			if auth && method == "GET" && path != "/stream" {
				var seq int64
				d.db.QueryRow("SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name='events'),0)").Scan(&seq)
				w.Header().Set("X-Event-Seq", strconv.FormatInt(seq, 10))
			}
			if err := next(w, r, device); err != nil {
				d.failure(w, err)
			}
		}))
	}
	handle("GET /health", false, func(w http.ResponseWriter, _ *http.Request, _ string) error {
		reply(w, 200, object{"status": "ok", "version": acp.Version})
		return nil
	})
	handle("POST /pair", false, d.pair)
	handle("POST /pairing-codes", true, d.pairingCode)
	handle("GET /devices", true, d.devices)
	handle("DELETE /devices/{device_id}", true, d.revoke)
	handle("GET /node", true, d.node)
	handle("GET /engines", true, d.listEngines)
	handle("GET /engines/{engine_id}", true, d.getEngine)
	handle("POST /engines/{engine_id}/test", true, d.testEngine)
	handle("GET /spaces", true, d.listRecords("spaces", ""))
	handle("GET /spaces/{space_id}/tree", true, d.spaceTree)
	handle("GET /spaces/{space_id}", true, d.getRecord("spaces", "space_id"))
	handle("POST /spaces", true, d.createSpace)
	handle("PATCH /spaces/{space_id}", true, d.patchSpace)
	handle("DELETE /spaces/{space_id}", true, d.archiveSpace)
	handle("GET /agents", true, d.listRecords("agents", ""))
	handle("GET /agents/{agent_id}", true, d.getRecord("agents", "agent_id"))
	handle("POST /agents", true, d.createAgent)
	handle("PATCH /agents/{agent_id}", true, d.patchAgent)
	handle("DELETE /agents/{agent_id}", true, d.deleteAgent)
	handle("GET /spaces/{space_id}/sources", true, d.listRecords("sources", "space_id"))
	handle("POST /spaces/{space_id}/sources", true, d.attachSource)
	handle("DELETE /sources/{source_id}", true, d.detachSource)
	handle("GET /sources/{source_id}/worktrees", true, d.listRecords("worktrees", "source_id"))
	handle("GET /sources/{source_id}/branches", true, d.listBranches)
	handle("POST /sources/{source_id}/worktrees", true, d.createWorktree)
	handle("DELETE /worktrees/{worktree_id}", true, d.removeWorktree)
	handle("GET /worktrees/{worktree_id}", true, d.getRecord("worktrees", "worktree_id"))
	handle("GET /worktrees/{worktree_id}/files", true, d.listWorktreeFiles)
	handle("GET /worktrees/{worktree_id}/file", true, d.readWorktreeFile)
	handle("GET /worktrees/{worktree_id}/diff", true, d.readWorktreeDiff)
	handle("GET /spaces/{space_id}/sessions", true, d.listRecords("sessions", "space_id"))
	handle("GET /sessions/{session_id}", true, d.getRecord("sessions", "session_id"))
	handle("POST /spaces/{space_id}/sessions", true, d.createSession)
	handle("PATCH /sessions/{session_id}", true, d.updateSession)
	handle("GET /history", true, d.searchHistory)
	handle("GET /sessions/{session_id}/messages", true, d.messages)
	handle("POST /sessions/{session_id}/messages", true, d.sendMessage)
	handle("POST /sessions/{session_id}/stop", true, d.stopSession)
	handle("GET /sessions/{session_id}/model", true, d.chatModel)
	handle("POST /sessions/{session_id}/model", true, d.chatModel)
	handle("GET /questions", true, d.listQuestions)
	handle("GET /permission-rules", true, d.listPermissionRules)
	handle("DELETE /permission-rules/{rule_id}", true, d.deletePermissionRule)
	handle("GET /permissions", true, d.listPermissions)
	handle("POST /permissions/{permission_id}/answer", true, d.answerPermission)
	handle("GET /stream", true, d.stream)
	router.Handle("POST /mcp", d.mcp)
	d.registerGoals(handle)
	d.registerIssues(handle)
	d.registerRoutines(handle)
	d.registerChecks(handle)
	d.registerAgentChat(handle)
	d.registerMemory(handle)
	d.registerTelemetry(handle)
	d.registerSkills(handle)
}
