package handlers

import (
	"database/sql"
	"net/http"
	"slices"
	"strconv"
	"strings"

	"factory/internal/store"
)

func (d *Server) spaceTree(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("space_id")
	space, err := d.db.Get("spaces", id)
	if err != nil {
		return err
	}
	sources, err := d.db.List("sources", id)
	if err != nil {
		return err
	}
	rows, err := d.db.Query(`SELECT w.data FROM worktrees w
		JOIN sources src ON src.id=w.parent WHERE src.parent=? ORDER BY w.id`, id)
	if err != nil {
		return err
	}
	worktrees := make(map[string][]object)
	byID := make(map[string]object)
	for rows.Next() {
		tree, err := store.ReadObject(rows)
		if err != nil {
			rows.Close()
			return err
		}
		tree["sessions"] = []object{}
		source := stringValue(tree["source_id"])
		worktrees[source] = append(worktrees[source], tree)
		byID[stringValue(tree["id"])] = tree
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}

	sessions, err := d.sessionSummaries(" AND s.parent=?", []any{id}, 0)
	if err != nil {
		return err
	}
	loose := []object{}
	for _, session := range sessions {
		tree := byID[stringValue(session["worktree_id"])]
		if tree == nil {
			loose = append(loose, session)
			continue
		}
		tree["sessions"] = append(tree["sessions"].([]object), session)
	}
	repos, other := []object{}, []object{}
	for _, source := range sources {
		if source["kind"] != "repo" {
			other = append(other, source)
			continue
		}
		trees := worktrees[stringValue(source["id"])]
		if trees == nil {
			trees = []object{}
		}
		repos = append(repos, object{"source": source, "worktrees": trees})
	}
	reply(w, 200, object{"space": space, "repos": repos, "loose_sessions": loose, "other_sources": other})
	return nil
}

func (d *Server) sessionSummaries(where string, args []any, limit int) ([]object, error) {
	query := `SELECT json_set(s.data,
	  '$.session_id', s.id,
	  '$.messages', (SELECT count(*) FROM messages m WHERE m.session_id=s.id),
	  '$.needs', (SELECT count(*) FROM permissions p WHERE p.session_id=s.id AND p.state='pending'),
	  '$.goal_state', (SELECT g.state FROM goals g WHERE g.parent=s.parent AND json_extract(g.data,'$.session_id')=s.id ORDER BY g.rowid DESC LIMIT 1),
	  '$.last_message_at', (SELECT json_extract(m.data,'$.created_at') FROM messages m WHERE m.session_id=s.id ORDER BY m.seq DESC LIMIT 1),
	  '$.snippet', (SELECT substr(json_extract(p.value,'$.text'),1,240) FROM messages m, json_each(m.data,'$.parts') p
	    WHERE m.session_id=s.id AND json_extract(p.value,'$.type')='text' ORDER BY m.seq DESC,p.key DESC LIMIT 1)
	) FROM sessions s JOIN spaces sp ON sp.id=s.parent WHERE json_extract(sp.data,'$.archived_at') IS NULL` + where +
		` ORDER BY COALESCE((SELECT json_extract(m.data,'$.created_at') FROM messages m WHERE m.session_id=s.id ORDER BY m.seq DESC LIMIT 1),
		  json_extract(s.data,'$.updated_at')) DESC,s.id DESC`
	if limit > 0 {
		query += " LIMIT ?"
		args = append(args, limit)
	}
	rows, err := d.db.Query(query, args...)
	if err != nil {
		return nil, err
	}
	items := []object{}
	for rows.Next() {
		session, err := store.ReadObject(rows)
		if err != nil {
			rows.Close()
			return nil, err
		}
		items = append(items, session)
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return nil, err
	}
	d.annotateSessions(items)
	return items, nil
}

func (d *Server) searchHistory(w http.ResponseWriter, r *http.Request, _ string) error {
	where, args := filters(r, map[string]string{"space_id": "s.parent", "worktree_id": "json_extract(s.data,'$.worktree_id')"})
	if query := strings.TrimSpace(r.URL.Query().Get("q")); query != "" {
		if len(query) > 256 {
			return bad("Search text is limited to 256 bytes")
		}
		where += ` AND (instr(lower(json_extract(s.data,'$.title')),lower(?))>0 OR EXISTS (
		  SELECT 1 FROM messages m, json_each(m.data,'$.parts') p WHERE m.session_id=s.id
		  AND json_extract(p.value,'$.type')='text' AND instr(lower(json_extract(p.value,'$.text')),lower(?))>0))`
		args = append(args, query, query)
	}
	limit := 50
	if raw := r.URL.Query().Get("limit"); raw != "" {
		var err error
		limit, err = strconv.Atoi(raw)
		if err != nil || limit < 1 || limit > 200 {
			return bad("limit must be between 1 and 200")
		}
	}
	items, err := d.sessionSummaries(where, args, limit)
	if err != nil {
		return err
	}
	reply(w, 200, object{"items": items, "next_cursor": nil})
	return nil
}

func (d *Server) updateSession(w http.ResponseWriter, r *http.Request, _ string) error {
	patch, err := body(w, r)
	if err != nil {
		return err
	}
	rawTitle, setTitle := patch["title"]
	title := strings.TrimSpace(stringValue(rawTitle))
	lead, setLead := patch["lead_agent_id"]
	if !setTitle && !setLead {
		return bad("Supply title or lead_agent_id")
	}
	if setTitle {
		if title == "" || len(title) > 128 {
			return bad("title must be between 1 and 128 bytes")
		}
	}
	id := r.PathValue("session_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	session, err := d.db.Get("sessions", id)
	if err != nil {
		return err
	}
	spaceID := stringValue(session["space_id"])
	space, err := d.db.Get("spaces", spaceID)
	if err != nil {
		return err
	}
	if space["archived_at"] != nil {
		return conflict("Space is archived")
	}
	if setLead {
		if _, busy := d.turns[id]; busy && stringValue(lead) != stringValue(session["lead_agent_id"]) {
			return conflict("Stop the active turn before changing the lead agent")
		}
		agentID := stringValue(lead)
		if agentID == "" {
			return bad("lead_agent_id is required when changing the lead")
		}
		agent, err := d.db.Get("agents", agentID)
		if err != nil {
			return err
		}
		if !agentAllowed(space, agent) {
			return problem{422, "outside_space", "Choose a lead agent available in this space"}
		}
		participants, _ := parseList(session["participants"])
		if !slices.Contains(participants, agentID) {
			session["participants"] = append(participants, agentID)
		}
		session["lead_agent_id"] = agentID
	}
	if setTitle {
		session["title"] = title
		delete(session, "auto_title_pending")
	}
	session["updated_at"] = timestamp()
	_, busy := d.turns[id]
	if err := d.transaction(func(tx *sql.Tx) error {
		return persistSessionUpdate(tx, session)
	}); err != nil {
		return err
	}
	session["busy"] = busy
	reply(w, 200, session)
	return nil
}

func persistSessionUpdate(tx *sql.Tx, session object) error {
	delete(session, "busy")
	if _, err := tx.Exec("UPDATE sessions SET data=? WHERE id=?", encode(session), session["id"]); err != nil {
		return err
	}
	for _, topic := range []string{"space:" + stringValue(session["space_id"]), "session:" + stringValue(session["id"])} {
		if err := emit(tx, topic, "session.updated", session); err != nil {
			return err
		}
	}
	return nil
}
