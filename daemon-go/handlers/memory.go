package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"path/filepath"
	"strings"

	"factory/internal/mcp"
	"factory/internal/memory"
)

const (
	memorySearchSchema = `{"type":"object","required":["query"],"properties":{"query":{"type":"string"},"k":{"type":"integer"}}}`
	memorySaveSchema   = `{"type":"object","required":["title","body"],"properties":{"title":{"type":"string"},"body":{"type":"string"},"scope":{"enum":["space","user","agent"]}}}`
)

type memoryState struct{ embed memory.Embedder }

func (d *Server) initMemory() {
	d.memory = &memoryState{embed: memory.NewLocal(filepath.Join(d.root, "models", "multilingual-e5-small"))}
	d.mcp.Handle("memory_search", "Search memory notes visible to this agent.", memorySearchSchema, d.memorySearch)
	d.mcp.Handle("memory_save", "Save a short durable fact. During a goal it stays pending until the goal is met.", memorySaveSchema, d.memorySave)
}

// StartMemory enables the local embedder: it downloads a missing model now and loads an installed one on first use; tests and `factory init` never call it.
func (d *Server) StartMemory() {
	if l, ok := d.memory.embed.(*memory.Local); ok {
		l.OnReady = d.reindexMemory
		l.Start(d.ctx)
	}
}

func (d *Server) closeMemory() {
	if l, ok := d.memory.embed.(*memory.Local); ok {
		l.Close()
	}
}

// reindexMemory embeds saved notes that were written while the model was still loading.
func (d *Server) reindexMemory() {
	rows, err := d.db.Query("SELECT id FROM memory_notes WHERE state='saved' AND rowid NOT IN (SELECT note_id FROM memory_vec)")
	if err != nil {
		d.log.Warn("memory reindex", "err", err)
		return
	}
	var ids []string
	for rows.Next() {
		var id string
		if rows.Scan(&id) == nil {
			ids = append(ids, id)
		}
	}
	rows.Close()
	for _, id := range ids {
		if err := d.indexNote(id); err != nil {
			d.log.Warn("memory reindex", "err", err)
			return
		}
	}
}

// indexNote embeds a saved note and indexes it, skipping notes deleted or demoted meanwhile.
func (d *Server) indexNote(id string) error {
	_, note, err := d.readNote(id)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	} else if err != nil {
		return err
	}
	vector, err := d.memory.embed.Embed(d.ctx, stringValue(note["title"])+"\n"+stringValue(note["body"]))
	if err != nil {
		return err
	}
	return d.transaction(func(tx *sql.Tx) error {
		var rowid int64
		err := tx.QueryRow("SELECT rowid FROM memory_notes WHERE id=? AND state='saved'", id).Scan(&rowid)
		if errors.Is(err, sql.ErrNoRows) {
			return nil
		} else if err != nil {
			return err
		}
		return memory.Index(tx, rowid, stringValue(note["scope_key"]), vector)
	})
}

func (d *Server) registerMemory(handle func(string, bool, endpoint)) {
	handle("GET /memory", true, d.listMemory)
	handle("POST /memory", true, d.createMemory)
	handle("GET /memory/{note_id}", true, d.getMemory)
	handle("PATCH /memory/{note_id}", true, d.patchMemory)
	handle("DELETE /memory/{note_id}", true, d.deleteMemory)
}

func memoryScopes(spaceID, agentID string) []string {
	keys := []string{"user"}
	if spaceID != "" {
		keys = append(keys, "space:"+spaceID)
	}
	if agentID != "" {
		keys = append(keys, "agent:"+agentID)
	}
	return keys
}

func (d *Server) memoryOn(agentID string) bool {
	agent, err := d.db.Get("agents", agentID)
	return err == nil && agent["memory_on"] != false
}

func (d *Server) retrieveNotes(spaceID, agentID, text string) []string {
	if !d.memoryOn(agentID) {
		return nil
	}
	notes, err := memory.Retrieve(d.ctx, d.db.DB, d.memory.embed, memoryScopes(spaceID, agentID), text, memory.TopK)
	if err != nil {
		d.log.Error("memory retrieval", "error", err)
	}
	lines := make([]string, len(notes))
	for i, n := range notes {
		lines[i] = n.Title + ": " + n.Body
	}
	return lines
}

func memoryTopic(note object) string {
	if scope := stringValue(note["scope_key"]); strings.HasPrefix(scope, "space:") {
		return scope
	}
	return "node"
}

func memorySpace(scopeKey string) string {
	if id, ok := strings.CutPrefix(scopeKey, "space:"); ok {
		return id
	}
	return ""
}

func (d *Server) memoryScopeKey(scope, id string) (string, error) {
	table := map[string]string{"space": "spaces", "agent": "agents"}[scope]
	switch {
	case scope == "user":
		return "user", nil
	case table == "" || id == "":
		return "", bad("scope must be space, user or agent, with scope_id for space and agent")
	}
	if _, err := d.db.Get(table, id); err != nil {
		return "", err
	}
	return scope + ":" + id, nil
}

type noteInput struct {
	scopeKey, title, body, actor, goalID string
	pinned, goalDone                     bool
}

func (d *Server) saveNote(in noteInput) (object, error) {
	title := strings.TrimSpace(in.title)
	if title == "" || len(title) > 128 || len(in.body) > 4000 {
		return nil, bad("title is required (at most 128 bytes) and body at most 4000 bytes")
	}
	state := "saved"
	if in.goalID != "" && !in.goalDone {
		state = "pending"
	}
	scope, _, _ := strings.Cut(in.scopeKey, ":")
	note := object{"id": newID("mem"), "scope": scope, "scope_key": in.scopeKey, "title": title, "body": in.body, "pinned": in.pinned,
		"uses": 0, "saved_by": in.actor, "state": state, "created_at": timestamp()}
	if in.goalID != "" && !in.goalDone {
		note["goal_id"] = in.goalID
	}
	err := d.transaction(func(tx *sql.Tx) error {
		_, err := tx.Exec("INSERT INTO memory_notes(id,parent,state,data) VALUES(?,?,?,?)", note["id"], in.scopeKey, state, encode(note))
		if err != nil {
			return err
		}
		if state == "saved" {
			return emit(tx, memoryTopic(note), "memory.saved", note)
		}
		return nil
	})
	if err == nil {
		if state == "saved" {
			if ierr := d.indexNote(stringValue(note["id"])); ierr != nil {
				d.log.Debug("memory index deferred", "err", ierr)
			}
		}
		d.recordActivity(memorySpace(in.scopeKey), in.actor, "memory.saved", "memory", stringValue(note["id"]), object{"title": title, "state": state})
	}
	return note, err
}

func (d *Server) readNote(id string) (int64, object, error) {
	var rowid int64
	var raw string
	if err := d.db.QueryRow("SELECT rowid,data FROM memory_notes WHERE id=?", id).Scan(&rowid, &raw); err != nil {
		return 0, nil, err
	}
	var note object
	return rowid, note, json.Unmarshal([]byte(raw), &note)
}

func (d *Server) listMemory(w http.ResponseWriter, r *http.Request, _ string) error {
	query, args := "SELECT data FROM memory_notes WHERE 1=1", []any{}
	if scope := r.URL.Query().Get("scope"); scope != "" {
		key, err := d.memoryScopeKey(scope, r.URL.Query().Get("scope_id"))
		if err != nil {
			return err
		}
		query, args = query+" AND parent=?", append(args, key)
	}
	if q := r.URL.Query().Get("q"); q != "" {
		query, args = query+" AND (json_extract(data,'$.title')||' '||json_extract(data,'$.body')) LIKE ?", append(args, "%"+q+"%")
	}
	rows, err := d.db.Query(query+" ORDER BY id", args...)
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		var raw string
		var note object
		if err := rows.Scan(&raw); err != nil || json.Unmarshal([]byte(raw), &note) != nil {
			return err
		}
		items = append(items, note)
	}
	reply(w, 200, object{"items": items})
	return rows.Err()
}

func (d *Server) getMemory(w http.ResponseWriter, r *http.Request, _ string) error {
	_, note, err := d.readNote(r.PathValue("note_id"))
	if err == nil {
		w.Header().Set("ETag", etag(note))
		reply(w, 200, note)
	}
	return err
}

func (d *Server) createMemory(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	key, err := d.memoryScopeKey(stringValue(input["scope"]), stringValue(input["scope_id"]))
	if err != nil {
		return err
	}
	pinned, _ := input["pinned"].(bool)
	note, err := d.saveNote(noteInput{scopeKey: key, title: stringValue(input["title"]), body: stringValue(input["body"]), actor: "you", pinned: pinned})
	if err == nil {
		w.Header().Set("ETag", etag(note))
		reply(w, 201, note)
	}
	return err
}

func (d *Server) patchMemory(w http.ResponseWriter, r *http.Request, _ string) error {
	patch, err := body(w, r)
	if err != nil {
		return err
	}
	id := r.PathValue("note_id")
	rowid, note, err := d.readNote(id)
	if err != nil {
		return err
	}
	if r.Header.Get("If-Match") != etag(note) {
		return problem{412, "precondition_failed", "Read the current ETag before updating"}
	}
	wasPinned := note["pinned"] == true
	for _, key := range []string{"title", "body", "pinned"} {
		if v, ok := patch[key]; ok {
			note[key] = v
		}
	}
	title, _ := note["title"].(string)
	text, _ := note["body"].(string)
	if _, isBool := note["pinned"].(bool); !isBool || strings.TrimSpace(title) == "" || len(title) > 128 || len(text) > 4000 {
		return bad("title is required (at most 128 bytes), body at most 4000 bytes, pinned a boolean")
	}
	var vector []float32
	reindex := patch["title"] != nil || patch["body"] != nil
	if reindex && note["state"] == "saved" {
		vector, _ = d.memory.embed.Embed(d.ctx, title+"\n"+text)
	}
	err = d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("UPDATE memory_notes SET data=? WHERE id=?", encode(note), id); err != nil {
			return err
		}
		if reindex {
			if err := memory.Unindex(tx, rowid); err != nil {
				return err
			}
			if vector != nil {
				if err := memory.Index(tx, rowid, stringValue(note["scope_key"]), vector); err != nil {
					return err
				}
			}
		}
		if note["state"] == "saved" {
			return emit(tx, memoryTopic(note), "memory.saved", note)
		}
		return nil
	})
	if err != nil {
		return err
	}
	action := "memory.updated"
	if wasPinned != (note["pinned"] == true) {
		action = "memory.pinned"
	}
	d.recordActivity(memorySpace(stringValue(note["scope_key"])), "you", action, "memory", id, object{"title": title})
	w.Header().Set("ETag", etag(note))
	reply(w, 200, note)
	return nil
}

func (d *Server) deleteMemory(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("note_id")
	rowid, note, err := d.readNote(id)
	if err != nil {
		return err
	}
	if err := d.removeNotes([]int64{rowid}, []object{note}); err != nil {
		return err
	}
	d.recordActivity(memorySpace(stringValue(note["scope_key"])), "you", "memory.deleted", "memory", id, object{"title": note["title"]})
	reply(w, 204, nil)
	return nil
}

func (d *Server) removeNotes(rowids []int64, notes []object) error {
	return d.transaction(func(tx *sql.Tx) error {
		for i, note := range notes {
			if err := memory.Unindex(tx, rowids[i]); err != nil {
				return err
			}
			if _, err := tx.Exec("DELETE FROM memory_notes WHERE id=?", note["id"]); err != nil {
				return err
			}
			if err := emit(tx, memoryTopic(note), "memory.deleted", object{"note_id": note["id"]}); err != nil {
				return err
			}
		}
		return nil
	})
}

func (d *Server) pendingNotes(goalID string) ([]int64, []object, error) {
	rows, err := d.db.Query("SELECT rowid,data FROM memory_notes WHERE state='pending' AND json_extract(data,'$.goal_id')=? ORDER BY id", goalID)
	if err != nil {
		return nil, nil, err
	}
	defer rows.Close()
	var rowids []int64
	var notes []object
	for rows.Next() {
		var rowid int64
		var raw string
		var note object
		if err := rows.Scan(&rowid, &raw); err != nil || json.Unmarshal([]byte(raw), &note) != nil {
			return nil, nil, err
		}
		rowids, notes = append(rowids, rowid), append(notes, note)
	}
	return rowids, notes, rows.Err()
}

// settleMemory promotes a goal's pending notes when it is done (merged or accepted, so it can no longer be reopened) and deletes them when it is cancelled.
func (d *Server) settleMemory(goalID string, done bool) {
	rowids, notes, err := d.pendingNotes(goalID)
	if err == nil && len(notes) > 0 && !done {
		err = d.removeNotes(rowids, notes)
	} else if err == nil && len(notes) > 0 {
		err = d.transaction(func(tx *sql.Tx) error {
			for _, note := range notes {
				note["state"] = "saved"
				if _, err := tx.Exec("UPDATE memory_notes SET state='saved',data=? WHERE id=?", encode(note), note["id"]); err != nil {
					return err
				}
				if err := emit(tx, memoryTopic(note), "memory.saved", note); err != nil {
					return err
				}
			}
			return nil
		})
		if err == nil {
			for _, note := range notes {
				if ierr := d.indexNote(stringValue(note["id"])); ierr != nil {
					d.log.Debug("memory index deferred", "err", ierr)
				}
			}
		}
	}
	if err != nil {
		d.log.Error("settle memory", "goal", goalID, "error", err)
	}
}

func (d *Server) memorySearch(ctx context.Context, s mcp.Session, args json.RawMessage) (any, error) {
	var in struct {
		Query string `json:"query"`
		K     int    `json:"k"`
	}
	if json.Unmarshal(args, &in) != nil || strings.TrimSpace(in.Query) == "" {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "query is required"}
	}
	if !d.memoryOn(s.AgentID) {
		return nil, &mcp.ToolError{Code: "forbidden", Message: "memory is off for this agent"}
	}
	notes, err := memory.Retrieve(ctx, d.db.DB, d.memory.embed, memoryScopes(s.SpaceID, s.AgentID), in.Query, in.K)
	if err != nil {
		return nil, err
	}
	items := make([]object, len(notes))
	for i, n := range notes {
		items[i] = object{"id": n.ID, "title": n.Title, "body": n.Body, "scope": n.Scope}
	}
	return object{"items": items}, nil
}

func (d *Server) memorySave(_ context.Context, s mcp.Session, args json.RawMessage) (any, error) {
	var in struct{ Title, Body, Scope string }
	if json.Unmarshal(args, &in) != nil {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "invalid memory_save input"}
	}
	if !d.memoryOn(s.AgentID) {
		return nil, &mcp.ToolError{Code: "forbidden", Message: "memory is off for this agent"}
	}
	key := ""
	switch in.Scope {
	case "", "space":
		key = "space:" + s.SpaceID
	case "user":
		key = "user"
	case "agent":
		key = "agent:" + s.AgentID
	}
	if key == "" || key == "space:" {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "scope must be space, user or agent, and space needs a space"}
	}
	goalID := ""
	if s.IssueID != "" {
		issue, err := d.db.Get("issues", s.IssueID)
		if err != nil {
			return nil, err
		}
		goalID = stringValue(issue["goal_id"])
	}
	goalDone := false
	if goalID != "" {
		g, err := d.db.Get("goals", goalID)
		if err != nil {
			return nil, err
		}
		switch g["state"] {
		case "cancelled":
			return nil, &mcp.ToolError{Code: "goal_closed", Message: "the goal was cancelled, so this note cannot be saved"}
		case "done":
			goalDone = true
		}
	}
	note, err := d.saveNote(noteInput{scopeKey: key, title: in.Title, body: in.Body, actor: "agent:" + s.AgentID, goalID: goalID, goalDone: goalDone})
	var p problem
	if errors.As(err, &p) {
		return nil, &mcp.ToolError{Code: p.code, Message: p.detail}
	}
	if err != nil {
		return nil, err
	}
	return object{"id": note["id"], "state": note["state"]}, nil
}

func (d *Server) agentMemoryList(agentID string) string {
	if !d.memoryOn(agentID) {
		return "Memory is off for this agent."
	}
	rows, err := d.db.Query("SELECT json_extract(data,'$.title'),json_extract(data,'$.body') FROM memory_notes WHERE parent=? AND state='saved' ORDER BY id", "agent:"+agentID)
	if err != nil {
		return "Could not read memory."
	}
	defer rows.Close()
	var lines []string
	for rows.Next() {
		var title, text string
		if rows.Scan(&title, &text) == nil {
			lines = append(lines, "- "+title+": "+text)
		}
	}
	if len(lines) == 0 {
		return "No memory notes for this agent."
	}
	return strings.Join(lines, "\n")
}
