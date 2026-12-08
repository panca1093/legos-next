package handlers

import (
	"crypto/sha256"
	"database/sql"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"math"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"

	"factory/internal/git"
)

func (d *Server) getRecord(table, id string) endpoint {
	return func(w http.ResponseWriter, r *http.Request, _ string) error {
		value, err := d.db.Get(table, r.PathValue(id))
		if err == nil {
			if table == "agents" || table == "spaces" || table == "routines" {
				w.Header().Set("ETag", etag(value))
			}
			if table == "sessions" {
				d.annotateSessions([]object{value})
			}
			if table == "agents" {
				d.annotateAgents([]object{value})
			}
			reply(w, 200, value)
		}
		return err
	}
}

func (d *Server) listRecords(table, parent string) endpoint {
	return func(w http.ResponseWriter, r *http.Request, _ string) error {
		id := r.PathValue(parent)
		if parent != "" {
			parents := "spaces"
			switch parent {
			case "source_id":
				parents = "sources"
			case "issue_id":
				parents = "issues"
			}
			if _, err := d.db.Get(parents, id); err != nil {
				return err
			}
		}
		values, err := d.db.List(table, id)
		if err == nil {
			if table == "sessions" {
				d.annotateSessions(values)
			}
			if table == "agents" {
				d.annotateAgents(values)
			}
			reply(w, 200, object{"items": values})
		}
		return err
	}
}
func (d *Server) createSpace(w http.ResponseWriter, r *http.Request, _ string) error {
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

func (d *Server) createAgent(w http.ResponseWriter, r *http.Request, _ string) error {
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

func (d *Server) attachSource(w http.ResponseWriter, r *http.Request, _ string) error {
	space := r.PathValue("space_id")
	spaceRecord, err := d.db.Get("spaces", space)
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
		if kind == "repo" && (path == "~" || strings.HasPrefix(path, "~/")) {
			home, err := os.UserHomeDir()
			if err != nil {
				return err
			}
			path = filepath.Join(home, strings.TrimPrefix(strings.TrimPrefix(path, "~"), "/"))
		}
		if !filepath.IsAbs(path) {
			return bad("path must be absolute")
		}
		real, err := filepath.EvalSymlinks(path)
		if errors.Is(err, fs.ErrPermission) {
			return problem{403, "source_unreadable", "The daemon does not have permission to read this folder"}
		}
		if err != nil {
			return bad("source path does not exist")
		}
		info, err := os.Stat(real)
		if errors.Is(err, fs.ErrPermission) {
			return problem{403, "source_unreadable", "The daemon does not have permission to read this folder"}
		}
		if err != nil || (kind != "doc" && !info.IsDir()) || (kind == "doc" && !info.Mode().IsRegular()) {
			return bad("source path has the wrong type")
		}
		value["path"] = real
		if kind == "repo" {
			base := stringValue(input["base_branch"])
			if base == "" {
				base = "main"
			}
			root, err := git.Run(r.Context(), real, "rev-parse", "--show-toplevel")
			if err != nil || root != real {
				return bad("source must be the root of a Git checkout")
			}
			if base == "HEAD" {
				base, err = git.Run(r.Context(), real, "symbolic-ref", "--quiet", "--short", "HEAD")
				if err != nil {
					return bad("Check out a local branch before adding this repository")
				}
			}
			if _, err := git.Run(r.Context(), real, "rev-parse", "--verify", "refs/heads/"+base+"^{commit}"); err != nil {
				return bad("base_branch must be a local branch")
			}
			value["base_branch"] = base
		}
	default:
		return bad("kind must be repo, folder, doc, or link")
	}
	value, err = d.db.Insert("sources", space, value)
	if err == nil {
		reply(w, 201, value)
	}
	return err
}
func etag(value object) string {
	if _, ok := value["engine_id"]; ok {
		value = maps.Clone(value)
		delete(value, "ready")
		delete(value, "status")
		delete(value, "doing")
	}
	return fmt.Sprintf(`"%x"`, sha256.Sum256([]byte(encode(value))))
}

func (d *Server) createRecord(w http.ResponseWriter, table, prefix string, value object) error {
	value["id"] = newID(prefix)
	if _, err := d.db.Insert(table, "", value); err != nil {
		return err
	}
	d.recordActivity(spaceScope(table, value), "you", strings.TrimSuffix(table, "s")+".created", strings.TrimSuffix(table, "s"), stringValue(value["id"]), object{"name": value["name"]})
	w.Header().Set("ETag", etag(value))
	if table == "agents" {
		d.annotateAgents([]object{value})
	}
	reply(w, 201, value)
	return nil
}

func (d *Server) spaceInput(input object) (object, error) {
	name := strings.TrimSpace(stringValue(input["name"]))
	if name == "" || len(name) > 128 {
		return nil, bad("name is required and must be at most 128 bytes")
	}
	agents, err := parseList(input["agent_ids"])
	if err != nil {
		return nil, bad("agent_ids must contain strings")
	}
	for _, id := range agents {
		if _, err := d.db.Get("agents", id); err != nil {
			return nil, err
		}
	}
	out := object{"name": name, "icon": stringValue(input["icon"]), "agent_ids": append([]string{}, agents...)}
	return out, budgetInput(out, input["budget"])
}

func budgetInput(out object, raw any) error {
	if raw == nil {
		return nil
	}
	in, ok := raw.(map[string]any)
	if !ok {
		return bad("budget must be an object")
	}
	budget := object{}
	for key, limit := range map[string]float64{"daily_tokens": 1e12, "daily_cost": 1e6} {
		if v, set := in[key]; set && v != nil {
			n, ok := v.(float64)
			if !ok || n < 0 || n > limit || key == "daily_tokens" && n != math.Trunc(n) {
				return bad("budget." + key + " must be a non-negative number up to " + strconv.FormatFloat(limit, 'f', -1, 64))
			}
			budget[key] = n
		}
	}
	for key := range in {
		if key != "daily_tokens" && key != "daily_cost" {
			return bad("budget accepts only daily_tokens and daily_cost")
		}
	}
	out["budget"] = budget
	return nil
}

func (d *Server) agentInput(input object) (object, error) {
	name, role, soul := strings.TrimSpace(stringValue(input["name"])), strings.TrimSpace(stringValue(input["role"])), stringValue(input["soul"])
	id := stringValue(input["engine_id"])
	if name == "" || role == "" || len(name) > 32 || len(role) > 48 || len(soul) > 4000 {
		return nil, bad("name and role are required and all agent fields must fit their size limits")
	}
	if _, ok := d.engine(id); !ok {
		return nil, bad("engine_id must identify a registered M1 engine")
	}
	access := stringValue(input["access"])
	if access == "" {
		access = "commands"
	}
	if access != "commands" {
		return nil, bad("This headless slice supports the commands policy")
	}
	spaces, err := parseList(input["space_ids"])
	if err != nil {
		return nil, bad("space_ids must contain strings")
	}
	for _, id := range spaces {
		if _, err := d.db.Get("spaces", id); err != nil {
			return nil, err
		}
	}
	skills, err := parseList(input["skills"])
	if err != nil {
		return nil, bad("skills must contain strings")
	}
	canLead, _ := input["can_lead"].(bool)
	memory, ok := input["memory_on"].(bool)
	out := object{"name": name, "role": role, "soul": soul, "engine_id": id, "access": access,
		"space_ids": append([]string{}, spaces...), "skills": append([]string{}, skills...), "can_lead": canLead,
		"memory_on": !ok || memory, "color": stringValue(input["color"])}
	for _, key := range []string{"can_delegate", "can_receive"} {
		if v, ok := input[key].(bool); ok {
			out[key] = v
		}
	}
	return out, budgetInput(out, input["budget"])
}

func (d *Server) patchSpace(w http.ResponseWriter, r *http.Request, _ string) error {
	return d.patchRecord(w, r, "spaces", r.PathValue("space_id"), d.spaceInput)
}

func (d *Server) patchAgent(w http.ResponseWriter, r *http.Request, _ string) error {
	return d.patchRecord(w, r, "agents", r.PathValue("agent_id"), d.agentInput)
}

func (d *Server) patchRecord(w http.ResponseWriter, r *http.Request, table, id string, validate func(object) (object, error)) error {
	patch, err := body(w, r)
	if err != nil {
		return err
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	value, err := d.db.Get(table, id)
	if err != nil {
		return err
	}
	if r.Header.Get("If-Match") != etag(value) {
		return problem{412, "precondition_failed", "Read the current ETag before updating"}
	}
	if value["archived_at"] != nil {
		return conflict("Space is archived")
	}
	original := object{"created_at": value["created_at"], "status": value["status"]}
	for key, item := range patch {
		value[key] = item
	}
	fields, err := validate(value)
	if err != nil {
		return err
	}
	fields["id"] = id
	for _, key := range []string{"created_at", "status"} {
		if original[key] != nil {
			fields[key] = original[key]
		}
	}
	if _, err := d.db.Exec("UPDATE "+table+" SET data=? WHERE id=?", encode(fields), id); err != nil {
		return err
	}
	d.recordActivity(spaceScope(table, fields), "you", strings.TrimSuffix(table, "s")+".updated", strings.TrimSuffix(table, "s"), id, object{"fields": slices.Sorted(maps.Keys(patch))})
	w.Header().Set("ETag", etag(fields))
	if table == "agents" {
		d.annotateAgents([]object{fields})
	}
	reply(w, 200, fields)
	return nil
}

func (d *Server) archiveSpace(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	id := r.PathValue("space_id")
	err := d.changeRecords(w, "UPDATE spaces SET data=json_set(data,'$.archived_at',?) WHERE id=?", timestamp(), id)
	if err == nil {
		d.recordActivity(id, "you", "space.archived", "space", id, nil)
	}
	return err
}

func (d *Server) deleteAgent(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("agent_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	var used int
	if err := d.db.QueryRow("SELECT count(*) FROM sessions,json_each(sessions.data,'$.participants') WHERE json_each.value=?", id).Scan(&used); err != nil {
		return err
	}
	if used != 0 {
		return conflict("The agent belongs to an existing session")
	}
	err := d.changeRecords(w, "DELETE FROM agents WHERE id=?", id)
	if err == nil {
		d.recordActivity("", "you", "agent.deleted", "agent", id, nil)
	}
	return err
}

func (d *Server) detachSource(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("source_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	var used int
	if err := d.db.QueryRow("SELECT count(*) FROM worktrees WHERE parent=?", id).Scan(&used); err != nil {
		return err
	}
	if used != 0 {
		return conflict("The source owns an existing worktree")
	}
	return d.changeRecords(w, "DELETE FROM sources WHERE id=?", id)
}

func (d *Server) changeRecords(w http.ResponseWriter, query string, args ...any) error {
	res, err := d.db.Exec(query, args...)
	if err != nil {
		return err
	}
	rows, err := res.RowsAffected()
	if err != nil {
		return err
	}
	if rows == 0 {
		return sql.ErrNoRows
	}
	reply(w, 204, nil)
	return nil
}
