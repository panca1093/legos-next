package main

import (
	"context"
	"crypto/sha256"
	"crypto/subtle"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/routing"
	"go.laravel.com/web"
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

func (d *daemon) failure(w http.ResponseWriter, err error) {
	var p problem
	switch {
	case errors.As(err, &p):
	case errors.Is(err, sql.ErrNoRows):
		p = problem{404, "not_found", "Resource not found"}
	default:
		d.log.Error("API request failed", "error", err)
		p = problem{500, "engine_error", "Internal daemon error"}
	}
	w.Header().Set("Content-Type", "application/problem+json")
	w.WriteHeader(p.status)
	fmt.Fprintln(w, encode(object{"type": "about:blank", "status": p.status, "title": http.StatusText(p.status), "code": p.code, "detail": p.detail}))
}

func body(w http.ResponseWriter, r *http.Request) (object, error) {
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 128<<10))
	var input object
	if err := decoder.Decode(&input); err != nil || input == nil {
		return nil, bad("Expected a JSON object")
	}
	if _, err := decoder.Token(); err != io.EOF {
		return nil, bad("Expected one JSON object")
	}
	return input, nil
}

type endpoint func(http.ResponseWriter, *http.Request, string) error

func (d *daemon) routes() (http.Handler, error) {
	router := routing.New()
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
			if err := next(w, r, device); err != nil {
				d.failure(w, err)
			}
		}))
	}
	handle("GET /health", false, func(w http.ResponseWriter, _ *http.Request, _ string) error {
		reply(w, 200, object{"status": "ok", "version": version})
		return nil
	})
	handle("POST /pair", false, d.pair)
	handle("GET /devices", true, d.devices)
	handle("DELETE /devices/{device_id}", true, d.revoke)
	handle("GET /node", true, d.node)
	handle("GET /engines", true, d.listEngines)
	handle("GET /engines/{engine_id}", true, d.getEngine)
	handle("POST /engines/{engine_id}/test", true, d.testEngine)
	handle("GET /spaces", true, d.listRecords("spaces", ""))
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
	handle("POST /sources/{source_id}/worktrees", true, d.createWorktree)
	handle("DELETE /worktrees/{worktree_id}", true, d.removeWorktree)
	handle("GET /worktrees/{worktree_id}", true, d.getRecord("worktrees", "worktree_id"))
	handle("GET /spaces/{space_id}/sessions", true, d.listRecords("sessions", "space_id"))
	handle("GET /sessions/{session_id}", true, d.getRecord("sessions", "session_id"))
	handle("POST /spaces/{space_id}/sessions", true, d.createSession)
	handle("GET /sessions/{session_id}/messages", true, d.messages)
	handle("POST /sessions/{session_id}/messages", true, d.sendMessage)
	handle("POST /sessions/{session_id}/stop", true, d.stopSession)
	handle("GET /permissions", true, d.listPermissions)
	handle("POST /permissions/{permission_id}/answer", true, d.answerPermission)
	handle("GET /stream", true, d.stream)
	handler, err := router.Handler()
	if err != nil {
		return nil, err
	}
	return &web.Kernel{Handler: handler}, nil
}

func (d *daemon) authenticate(r *http.Request) (string, error) {
	token, ok := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
	if ok && len(token) <= 128 {
		var device string
		digest := sha256.Sum256([]byte(token))
		err := d.db.QueryRow("SELECT id FROM devices WHERE digest=?", digest[:]).Scan(&device)
		if err == nil {
			return device, nil
		}
		if !errors.Is(err, sql.ErrNoRows) {
			return "", err
		}
	}
	return "", problem{401, "unauthenticated", "A paired device token is required"}
}

func (d *daemon) pair(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	name, platform, code := stringValue(input["device_name"]), stringValue(input["platform"]), stringValue(input["code"])
	if strings.TrimSpace(name) == "" || len(name) > 64 || !slices.Contains([]string{"cli", "macos", "windows", "android", "ios"}, platform) {
		return bad("device_name and platform are required")
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	if d.code == "" || time.Now().After(d.expires) || subtle.ConstantTimeCompare([]byte(code), []byte(d.code)) != 1 {
		return bad("Invalid or expired pairing code")
	}
	id, token := newID("dev"), secret(32)
	digest := sha256.Sum256([]byte(token))
	if _, err := d.db.Exec("INSERT INTO devices(id,digest,name,platform) VALUES(?,?,?,?)", id, digest[:], name, platform); err != nil {
		return err
	}
	d.code = ""
	reply(w, 201, object{"device": object{"id": id, "name": name, "platform": platform}, "token": token})
	return nil
}

func (d *daemon) devices(w http.ResponseWriter, _ *http.Request, _ string) error {
	rows, err := d.db.Query("SELECT id,name,platform FROM devices WHERE digest IS NOT NULL ORDER BY id")
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		var id, name, platform string
		if err := rows.Scan(&id, &name, &platform); err != nil {
			return err
		}
		items = append(items, object{"id": id, "name": name, "platform": platform})
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *daemon) revoke(w http.ResponseWriter, r *http.Request, _ string) error {
	if err := d.transaction(func(tx *sql.Tx) error {
		result, err := tx.Exec("UPDATE devices SET digest=NULL WHERE id=? AND digest IS NOT NULL", r.PathValue("device_id"))
		if err != nil {
			return err
		}
		count, err := result.RowsAffected()
		if err == nil && count == 0 {
			return sql.ErrNoRows
		}
		return err
	}); err != nil {
		return err
	}
	reply(w, 204, nil)
	return nil
}

func (d *daemon) node(w http.ResponseWriter, _ *http.Request, _ string) error {
	counts := object{"active_goals": 0}
	for _, table := range []string{"spaces", "agents", "worktrees"} {
		var count int
		if err := d.db.QueryRow("SELECT count(*) FROM " + table).Scan(&count); err != nil {
			return err
		}
		counts[table] = count
	}
	ready := 0
	for _, e := range d.engines {
		if _, err := exec.LookPath(e.command); err == nil {
			ready++
		}
	}
	reply(w, 200, object{"name": "Legos", "version": version, "acp_protocol_version": 1, "engines_ready": ready, "counts": counts})
	return nil
}

func (d *daemon) listEngines(w http.ResponseWriter, _ *http.Request, _ string) error {
	var engines []object
	keys := make([]string, 0, len(d.engines))
	for key := range d.engines {
		keys = append(keys, key)
	}
	slices.Sort(keys)
	for _, key := range keys {
		engines = append(engines, d.engines[key].api())
	}
	reply(w, 200, object{"items": engines})
	return nil
}

func (d *daemon) getEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	e, ok := d.engines[r.PathValue("engine_id")]
	if !ok {
		return sql.ErrNoRows
	}
	reply(w, 200, e.api())
	return nil
}

func (d *daemon) testEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	e, ok := d.engines[r.PathValue("engine_id")]
	if !ok {
		return sql.ErrNoRows
	}
	result, err := probeEngine(r.Context(), e)
	if err != nil {
		return problem{502, "engine_error", err.Error()}
	}
	reply(w, 200, result)
	return nil
}

func (d *daemon) getRecord(table, id string) endpoint {
	return func(w http.ResponseWriter, r *http.Request, _ string) error {
		value, err := d.get(table, r.PathValue(id))
		if err == nil {
			if table == "agents" || table == "spaces" {
				w.Header().Set("ETag", etag(value))
			}
			if table == "sessions" {
				d.annotateSessions([]object{value})
			}
			reply(w, 200, value)
		}
		return err
	}
}

func (d *daemon) listRecords(table, parent string) endpoint {
	return func(w http.ResponseWriter, r *http.Request, _ string) error {
		id := r.PathValue(parent)
		if parent != "" {
			parents := "spaces"
			if parent == "source_id" {
				parents = "sources"
			}
			if _, err := d.get(parents, id); err != nil {
				return err
			}
		}
		values, err := d.list(table, id)
		if err == nil {
			if table == "sessions" {
				d.annotateSessions(values)
			}
			reply(w, 200, object{"items": values})
		}
		return err
	}
}

func (d *daemon) annotateSessions(sessions []object) {
	d.mu.Lock()
	defer d.mu.Unlock()
	for _, session := range sessions {
		_, session["busy"] = d.turns[stringValue(session["id"])]
	}
}

func (d *daemon) createSpace(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	value, err := d.spaceInput(input)
	if err != nil {
		return err
	}
	return d.createRecord(w, "spaces", "spc", value)
}

func (d *daemon) createAgent(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	value, err := d.agentInput(input)
	if err != nil {
		return err
	}
	value["status"], value["created_at"] = "idle", timestamp()
	return d.createRecord(w, "agents", "agt", value)
}

func (d *daemon) attachSource(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	space := r.PathValue("space_id")
	spaceRecord, err := d.get("spaces", space)
	if err != nil {
		return err
	}
	if spaceRecord["archived_at"] != nil {
		return conflict("Space is archived")
	}
	input, err := body(w, r)
	if err != nil {
		return err
	}
	kind, name := stringValue(input["kind"]), strings.TrimSpace(stringValue(input["name"]))
	if name == "" {
		return bad("name is required")
	}
	value := object{"id": newID("src"), "space_id": space, "kind": kind, "name": name}
	switch kind {
	case "link":
		link, err := url.Parse(stringValue(input["url"]))
		if err != nil || link.Host == "" || (link.Scheme != "https" && link.Scheme != "http") || link.User != nil {
			return bad("a link must be an HTTP or HTTPS URL without credentials")
		}
		value["url"] = link.String()
	case "repo", "folder", "doc":
		path := stringValue(input["path"])
		if !filepath.IsAbs(path) {
			return bad("path must be absolute")
		}
		real, err := filepath.EvalSymlinks(path)
		if err != nil {
			return bad("source path does not exist")
		}
		info, err := os.Stat(real)
		if err != nil || (kind != "doc" && !info.IsDir()) || (kind == "doc" && !info.Mode().IsRegular()) {
			return bad("source path has the wrong type")
		}
		value["path"] = real
		if kind == "repo" {
			base := stringValue(input["base_branch"])
			if base == "" {
				base = "main"
			}
			root, err := git(r.Context(), real, "rev-parse", "--show-toplevel")
			if err != nil || root != real {
				return bad("source must be the root of a Git checkout")
			}
			if _, err := git(r.Context(), real, "rev-parse", "--verify", "refs/heads/"+base+"^{commit}"); err != nil {
				return bad("base_branch must be a local branch")
			}
			value["base_branch"] = base
		}
	default:
		return bad("kind must be repo, folder, doc, or link")
	}
	value, err = d.insert("sources", space, value)
	if err == nil {
		reply(w, 201, value)
	}
	return err
}

func git(ctx context.Context, dir string, args ...string) (string, error) {
	cmd := exec.CommandContext(ctx, "git", append([]string{"-c", "core.hooksPath=" + os.DevNull, "-c", "submodule.recurse=false"}, args...)...)
	cmd.Dir = dir
	out, err := cmd.CombinedOutput()
	if err != nil {
		return "", fmt.Errorf("git %s: %w", args[0], err)
	}
	return strings.TrimSpace(string(out)), nil
}

func agentAllowed(space, agent object) bool {
	spaces, _ := parseList(agent["space_ids"])
	agents, _ := parseList(space["agent_ids"])
	return (len(spaces) == 0 || slices.Contains(spaces, stringValue(space["id"]))) &&
		(len(agents) == 0 || slices.Contains(agents, stringValue(agent["id"])))
}

func (d *daemon) createSession(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	spaceID := r.PathValue("space_id")
	space, err := d.get("spaces", spaceID)
	if err != nil {
		return err
	}
	if space["archived_at"] != nil {
		return conflict("Space is archived")
	}
	input, err := body(w, r)
	if err != nil {
		return err
	}
	lead, mode := stringValue(input["lead_agent_id"]), stringValue(input["mode"])
	agents, err := d.list("agents", "")
	if err != nil {
		return err
	}
	participants := []string{}
	for _, agent := range agents {
		if agentAllowed(space, agent) {
			id := stringValue(agent["id"])
			participants = append(participants, id)
			if lead == "" && agent["can_lead"] == true {
				lead = id
			}
		}
	}
	if !slices.Contains(participants, lead) {
		return problem{422, "outside_space", "Choose a lead agent available in this space"}
	}
	id := newID("ses")
	title := stringValue(input["title"])
	if title == "" {
		title = "New session"
	}
	value := object{"id": id, "space_id": spaceID, "title": title, "mode": mode, "lead_agent_id": lead,
		"worktree_id": nil, "participants": participants, "busy": false, "updated_at": timestamp()}
	var worktree object
	var repo string
	switch mode {
	case "none":
		if stringValue(input["source_id"]) != "" {
			return bad("mode none does not take a repo source")
		}
	case "branch":
		source, err := d.get("sources", stringValue(input["source_id"]))
		if err != nil {
			return err
		}
		if source["space_id"] != spaceID || source["kind"] != "repo" {
			return problem{422, "outside_space", "The source must be a repo in this space"}
		}
		branch := stringValue(input["branch"])
		if branch == "" {
			branch = "session/" + id
		}
		repo = stringValue(source["path"])
		worktree, err = d.addWorktree(r.Context(), source, branch, "")
		if err != nil {
			return err
		}
		value["worktree_id"] = worktree["id"]
	default:
		return bad("This headless slice supports branch and none session modes")
	}
	err = d.transaction(func(tx *sql.Tx) error {
		if worktree != nil {
			if _, err := tx.Exec("INSERT INTO worktrees(id,parent,data) VALUES(?,?,?)", worktree["id"], worktree["source_id"], encode(worktree)); err != nil {
				return err
			}
			if err := emit(tx, "space:"+spaceID, "worktree.updated", worktree); err != nil {
				return err
			}
		}
		_, err := tx.Exec("INSERT INTO sessions(id,parent,data) VALUES(?,?,?)", id, spaceID, encode(value))
		return err
	})
	if err != nil {
		if worktree != nil {
			d.rollbackWorktree(repo, worktree)
		}
		return err
	}
	reply(w, 201, value)
	return nil
}

func (d *daemon) messages(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("session_id")
	if _, err := d.get("sessions", id); err != nil {
		return err
	}
	after, limit := int64(0), int64(50)
	for key, value := range map[string]*int64{"after_seq": &after, "limit": &limit} {
		if raw := r.URL.Query().Get(key); raw != "" {
			n, err := strconv.ParseInt(raw, 10, 64)
			if err != nil || n < 0 {
				return bad(key + " must be a nonnegative integer")
			}
			*value = n
		}
	}
	if limit < 1 || limit > 200 {
		return bad("limit must be between 1 and 200")
	}
	items, err := d.messageHistory(id, after, limit, false)
	if err != nil {
		return err
	}
	reply(w, 200, object{"items": items, "next_cursor": nil})
	return nil
}

func (d *daemon) messageHistory(session string, after, limit int64, newest bool) ([]object, error) {
	order := " ASC"
	if newest {
		order = " DESC"
	}
	rows, err := d.db.Query("SELECT data FROM messages WHERE session_id=? AND seq>? ORDER BY seq"+order+" LIMIT ?", session, after, limit)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	messages := []object{}
	for rows.Next() {
		msg, err := readObject(rows)
		if err != nil {
			return nil, err
		}
		messages = append(messages, msg)
	}
	if newest {
		slices.Reverse(messages)
	}
	return messages, rows.Err()
}

var mention = regexp.MustCompile(`^@([a-zA-Z0-9_.-]+)([ ,:]|$)`)

func (d *daemon) sendMessage(w http.ResponseWriter, r *http.Request, device string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	text, key := stringValue(input["text"]), r.Header.Get("Idempotency-Key")
	if strings.TrimSpace(text) == "" || len([]rune(text)) > 20000 || strings.TrimSpace(key) == "" || len(key) > 128 {
		return bad("Expected text and an Idempotency-Key")
	}
	id := r.PathValue("session_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	var priorText, priorResponse string
	err = d.db.QueryRow("SELECT text,response FROM idempotency WHERE session_id=? AND device_id=? AND key=? AND created_at>=?",
		id, device, key, time.Now().Add(-24*time.Hour).Unix()).Scan(&priorText, &priorResponse)
	if err == nil {
		if priorText != text {
			return problem{409, "idempotency_conflict", "This Idempotency-Key belongs to different text"}
		}
		reply(w, 202, json.RawMessage(priorResponse))
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	session, err := d.get("sessions", id)
	if err != nil {
		return err
	}
	if _, ok := d.turns[id]; ok {
		return conflict("A turn is already running in this session")
	}
	space, err := d.get("spaces", stringValue(session["space_id"]))
	if err != nil {
		return err
	}
	if space["archived_at"] != nil {
		return conflict("Space is archived")
	}
	agent, err := d.get("agents", stringValue(session["lead_agent_id"]))
	if err != nil {
		return err
	}
	if match := mention.FindStringSubmatch(text); len(match) > 1 {
		ids, _ := parseList(session["participants"])
		var matched object
		for _, agentID := range ids {
			candidate, err := d.get("agents", agentID)
			if err != nil {
				return err
			}
			if strings.EqualFold(stringValue(candidate["name"]), match[1]) {
				if matched != nil {
					return bad("The agent mention is ambiguous")
				}
				matched = candidate
			}
		}
		if matched == nil {
			return problem{422, "outside_space", "Mentioned agent is not available in this session"}
		}
		agent = matched
	}
	if !agentAllowed(space, agent) {
		return problem{422, "outside_space", "The selected agent is no longer available in this space"}
	}
	e := d.engines[stringValue(agent["engine_id"])]
	if d.active[e.id()] >= 2 {
		return problem{429, "rate_limited", "All slots for this engine are busy"}
	}
	if _, err := exec.LookPath(e.command); err != nil {
		return problem{502, "engine_error", "The selected engine executable is missing"}
	}
	if d.ctx.Err() != nil {
		return problem{503, "shutting_down", "Daemon is shutting down"}
	}
	message := newMessage(id, object{"kind": "user", "device_id": device}, object{"type": "text", "text": text})
	response := object{"message": message, "routed_to": []string{stringValue(agent["id"])}, "answered_card": nil}
	if err := d.transaction(func(tx *sql.Tx) error {
		if err := addMessage(tx, message); err != nil {
			return err
		}
		_, err := tx.Exec("INSERT INTO idempotency(session_id,device_id,key,text,response,created_at) VALUES(?,?,?,?,?,?) "+
			"ON CONFLICT(session_id,device_id,key) DO UPDATE SET text=excluded.text,response=excluded.response,created_at=excluded.created_at",
			id, device, key, text, encode(response), time.Now().Unix())
		return err
	}); err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(d.ctx, 15*time.Minute)
	d.turns[id] = cancel
	d.active[e.id()]++
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		defer cancel()
		defer func() {
			d.mu.Lock()
			delete(d.turns, id)
			d.active[e.id()]--
			d.mu.Unlock()
		}()
		if err := d.turn(ctx, e, session, agent); err != nil {
			d.log.Warn("agent turn ended", "session_id", id, "engine", e.key, "error", err)
			note := "Engine turn failed. Check the daemon log."
			if ctx.Err() != nil {
				note = "Engine turn stopped."
			}
			if err := d.transaction(func(tx *sql.Tx) error {
				return addMessage(tx, newMessage(id, object{"kind": "system"}, object{"type": "text", "text": note}))
			}); err != nil {
				d.log.Error("record failed turn", "error", err)
			}
		}
	}()
	reply(w, 202, response)
	return nil
}

func (d *daemon) stopSession(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("session_id")
	if _, err := d.get("sessions", id); err != nil {
		return err
	}
	d.mu.Lock()
	if stop := d.turns[id]; stop != nil {
		stop()
	}
	d.mu.Unlock()
	reply(w, 202, nil)
	return nil
}
