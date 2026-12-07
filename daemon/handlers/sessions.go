package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"os"
	"os/exec"
	"slices"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	"factory/internal/chat"
	"factory/internal/git"
	"factory/internal/store"
)

func (d *Server) annotateSessions(sessions []object) {
	d.mu.Lock()
	defer d.mu.Unlock()
	for _, session := range sessions {
		_, session["busy"] = d.turns[stringValue(session["id"])]
	}
}
func agentAllowed(space, agent object) bool {
	spaces, _ := parseList(agent["space_ids"])
	agents, _ := parseList(space["agent_ids"])
	return (len(spaces) == 0 || slices.Contains(spaces, stringValue(space["id"]))) &&
		(len(agents) == 0 || slices.Contains(agents, stringValue(agent["id"])))
}

func (d *Server) createSession(w http.ResponseWriter, r *http.Request, _ string) error {
	spaceID := r.PathValue("space_id")
	space, err := d.db.Get("spaces", spaceID)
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
	agents, err := d.db.List("agents", "")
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
	title := strings.TrimSpace(stringValue(input["title"]))
	autoTitle := title == ""
	if autoTitle {
		title = "New session"
	}
	value := object{"id": id, "space_id": spaceID, "title": title, "mode": mode, "lead_agent_id": lead,
		"worktree_id": nil, "participants": participants, "busy": false, "updated_at": timestamp()}
	if autoTitle {
		value["auto_title_pending"] = true
	}
	var worktree object
	var repo string
	unlock := func() {}
	defer func() { unlock() }()
	lock := func() {
		d.mu.Lock()
		unlock = func() { d.mu.Unlock(); unlock = func() {} }
	}
	switch mode {
	case "none":
		if stringValue(input["source_id"]) != "" || stringValue(input["worktree_id"]) != "" {
			return bad("mode none does not take a repo source or worktree")
		}
	case "branch", "reuse", "checkout":
		source, err := d.db.Get("sources", stringValue(input["source_id"]))
		if err != nil {
			return err
		}
		if source["space_id"] != spaceID || source["kind"] != "repo" {
			return problem{422, "outside_space", "The source must be a repo in this space"}
		}
		if mode == "checkout" {
			repo = stringValue(source["path"])
			branch := stringValue(input["branch"])
			if branch == "" {
				return bad("Choose the currently checked-out branch")
			}
			tree := object{"id": newID("wt"), "source_id": source["id"], "branch": branch, "path": repo, "state": "active", "external": true}
			if _, err := worktreeDirectory(r.Context(), tree); err != nil {
				return err
			}
			sha, err := git.Run(r.Context(), repo, "rev-parse", "HEAD")
			if err != nil {
				return err
			}
			lock()
			existing, err := store.ReadObject(d.db.QueryRow(`SELECT data FROM worktrees WHERE parent=?
				AND json_extract(data,'$.external')=1 AND json_extract(data,'$.branch')=?`, source["id"], branch))
			if err == nil {
				value["worktree_id"] = existing["id"]
				break
			}
			if !errors.Is(err, sql.ErrNoRows) {
				return err
			}
			tree["base_sha"] = sha
			worktree, value["worktree_id"] = tree, tree["id"]
			break
		}
		if mode == "reuse" {
			lock()
			tree, err := d.db.Get("worktrees", stringValue(input["worktree_id"]))
			if err != nil {
				return err
			}
			if tree["source_id"] != source["id"] {
				return problem{422, "outside_space", "Choose a worktree from this repository"}
			}
			var candidate bool
			if err := d.db.QueryRow("SELECT EXISTS(SELECT 1 FROM goals WHERE json_extract(data,'$.candidate.worktree_id')=?)", tree["id"]).Scan(&candidate); err != nil {
				return err
			}
			info, err := os.Stat(stringValue(tree["path"]))
			if candidate || tree["external"] == true || tree["state"] != "active" || err != nil || !info.IsDir() {
				return conflict("Choose an active session worktree")
			}
			value["worktree_id"] = tree["id"]
			break
		}
		branch := stringValue(input["branch"])
		if branch == "" {
			branch = "session/" + id
		}
		repo = stringValue(source["path"])
		base := ""
		if from := stringValue(input["from_branch"]); from != "" {
			base = "refs/heads/" + from
			if _, err := git.Run(r.Context(), repo, "show-ref", "--verify", "--quiet", base); err != nil {
				return bad("Choose an existing local base branch")
			}
		}
		worktree, err = d.addWorktree(r.Context(), source, branch, base)
		if err != nil {
			return err
		}
		value["worktree_id"] = worktree["id"]
	default:
		return bad("Session mode must be branch, reuse, checkout, or none")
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
		if _, err := tx.Exec("INSERT INTO sessions(id,parent,data) VALUES(?,?,?)", id, spaceID, encode(value)); err != nil {
			return err
		}
		return emit(tx, "space:"+spaceID, "session.created", value)
	})
	unlock()
	if err != nil {
		if worktree != nil && worktree["external"] != true {
			d.rollbackWorktree(repo, worktree)
		}
		return err
	}
	reply(w, 201, value)
	return nil
}

func sessionTitle(text string) string {
	line, _, _ := strings.Cut(strings.TrimSpace(text), "\n")
	title := strings.Join(strings.Fields(line), " ")
	const limit = 80
	if len(title) <= limit {
		return title
	}
	end := limit
	for !utf8.RuneStart(title[end]) {
		end--
	}
	if space := strings.LastIndexByte(title[:end], ' '); space > limit/2 {
		end = space
	}
	return title[:end] + "…"
}

func (d *Server) messages(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("session_id")
	if _, err := d.db.Get("sessions", id); err != nil {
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
	items, err := d.messageHistory(id, after, limit, r.URL.Query().Get("latest") == "true")
	if err != nil {
		return err
	}
	reply(w, 200, object{"items": items, "next_cursor": nil})
	return nil
}

func (d *Server) messageHistory(session string, after, limit int64, newest bool) ([]object, error) {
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
		msg, err := store.ReadObject(rows)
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
func (d *Server) sendMessage(w http.ResponseWriter, r *http.Request, device string) error {
	text, attachments, signature, err := chatMessageInput(w, r)
	if err != nil {
		return err
	}
	key := r.Header.Get("Idempotency-Key")
	if strings.TrimSpace(key) == "" || len(key) > 128 {
		return bad("Expected an Idempotency-Key")
	}
	id := r.PathValue("session_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	var priorText, priorResponse string
	err = d.db.QueryRow("SELECT text,response FROM idempotency WHERE session_id=? AND device_id=? AND key=? AND created_at>=?",
		id, device, key, time.Now().Add(-24*time.Hour).Unix()).Scan(&priorText, &priorResponse)
	if err == nil {
		if priorText != signature {
			return problem{409, "idempotency_conflict", "This Idempotency-Key belongs to a different message"}
		}
		reply(w, 202, json.RawMessage(priorResponse))
		return nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	session, err := d.db.Get("sessions", id)
	if err != nil {
		return err
	}
	var questionID string
	record := func(message, response object) error {
		cleanup, err := d.writeAttachments(message, attachments)
		if err != nil {
			return err
		}
		err = d.transaction(func(tx *sql.Tx) error {
			if questionID != "" {
				if err := resolveQuestion(tx, "id", questionID, "answered", text); err != nil {
					return err
				}
			}
			if err := addMessage(tx, message); err != nil {
				return err
			}
			if session["auto_title_pending"] == true {
				session["title"] = sessionTitle(text)
				if session["title"] == "" && len(attachments) != 0 {
					session["title"] = sessionTitle(attachments[0].Name)
				}
				session["updated_at"] = timestamp()
				delete(session, "auto_title_pending")
				if err := persistSessionUpdate(tx, session); err != nil {
					return err
				}
			}
			_, err := tx.Exec("INSERT INTO idempotency(session_id,device_id,key,text,response,created_at) VALUES(?,?,?,?,?,?) "+
				"ON CONFLICT(session_id,device_id,key) DO UPDATE SET text=excluded.text,response=excluded.response,created_at=excluded.created_at",
				id, device, key, signature, encode(response), time.Now().Unix())
			return err
		})
		if err != nil {
			cleanup()
		}
		return err
	}
	var card string
	var answered bool
	if len(attachments) == 0 {
		card, answered, err = d.textAnswer(id, text, device)
		for i := 0; err == nil && !answered && i < len(d.cardAnswerers); i++ {
			card, answered, err = d.cardAnswerers[i](id, text, device)
		}
	}
	if err != nil {
		return err
	}
	if answered {
		message := newMessage(id, object{"kind": "user", "device_id": device}, object{"type": "text", "text": text})
		response := object{"message": message, "routed_to": []string{}, "answered_card": card}
		if err := record(message, response); err != nil {
			return err
		}
		reply(w, 202, response)
		return nil
	}
	if _, ok := d.turns[id]; ok {
		return conflict("A turn is already running in this session")
	}
	if session["mode"] == "checkout" {
		tree, err := d.db.Get("worktrees", stringValue(session["worktree_id"]))
		if err != nil {
			return err
		}
		if _, err := worktreeDirectory(r.Context(), tree); err != nil {
			return err
		}
	}
	space, err := d.db.Get("spaces", stringValue(session["space_id"]))
	if err != nil {
		return err
	}
	if space["archived_at"] != nil {
		return conflict("Space is archived")
	}
	leadID := stringValue(session["lead_agent_id"])
	var askedBy string
	err = d.db.QueryRow("SELECT id,json_extract(data,'$.agent_id') FROM questions WHERE session_id=? AND issue_id='' AND state='pending'", id).Scan(&questionID, &askedBy)
	if err == nil {
		leadID = askedBy
	} else if !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	agent, err := d.db.Get("agents", leadID)
	if err != nil {
		return err
	}
	if name := chat.Mention(text); name != "" && questionID == "" {
		ids, _ := parseList(session["participants"])
		var matched object
		for _, agentID := range ids {
			candidate, err := d.db.Get("agents", agentID)
			if err != nil {
				return err
			}
			if strings.EqualFold(stringValue(candidate["name"]), name) {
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
	e, registered := d.engine(stringValue(agent["engine_id"]))
	if !registered {
		return problem{502, "engine_error", "The selected engine is no longer registered"}
	}
	if d.active[e.ID()] >= 2 {
		return problem{429, "rate_limited", "All slots for this engine are busy"}
	}
	if _, err := exec.LookPath(e.Command); err != nil {
		return problem{502, "engine_error", "The selected engine executable is missing"}
	}
	if d.ctx.Err() != nil {
		return problem{503, "shutting_down", "Daemon is shutting down"}
	}
	message := newMessage(id, object{"kind": "user", "device_id": device}, object{"type": "text", "text": text})
	response := object{"message": message, "routed_to": []string{stringValue(agent["id"])}, "answered_card": nil}
	if questionID != "" {
		response["answered_card"] = questionID
	}
	if err := record(message, response); err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(d.ctx, 15*time.Minute)
	d.turns[id] = cancel
	d.active[e.ID()]++
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		defer cancel()
		defer func() {
			d.mu.Lock()
			delete(d.turns, id)
			d.active[e.ID()]--
			d.mu.Unlock()
		}()
		if err := d.turn(ctx, e, session, agent); err != nil {
			d.log.Warn("agent turn ended", "session_id", id, "engine", e.Key, "error", err)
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

func (d *Server) stopSession(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("session_id")
	if _, err := d.db.Get("sessions", id); err != nil {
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
