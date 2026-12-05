package main

import (
	"context"
	"crypto/sha256"
	"database/sql"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"
)

func etag(value object) string {
	return fmt.Sprintf(`"%x"`, sha256.Sum256([]byte(encode(value))))
}

func (d *daemon) createRecord(w http.ResponseWriter, table, prefix string, value object) error {
	value["id"] = newID(prefix)
	if _, err := d.insert(table, "", value); err != nil {
		return err
	}
	w.Header().Set("ETag", etag(value))
	reply(w, 201, value)
	return nil
}

func (d *daemon) spaceInput(input object) (object, error) {
	name := strings.TrimSpace(stringValue(input["name"]))
	if name == "" || len(name) > 128 {
		return nil, bad("name is required and must be at most 128 bytes")
	}
	agents, err := parseList(input["agent_ids"])
	if err != nil {
		return nil, bad("agent_ids must contain strings")
	}
	for _, id := range agents {
		if _, err := d.get("agents", id); err != nil {
			return nil, err
		}
	}
	return object{"name": name, "icon": stringValue(input["icon"]), "agent_ids": append([]string{}, agents...)}, nil
}

func (d *daemon) agentInput(input object) (object, error) {
	name, role, soul := strings.TrimSpace(stringValue(input["name"])), strings.TrimSpace(stringValue(input["role"])), stringValue(input["soul"])
	id := stringValue(input["engine_id"])
	if name == "" || role == "" || len(name) > 32 || len(role) > 48 || len(soul) > 4000 {
		return nil, bad("name and role are required and all agent fields must fit their size limits")
	}
	if _, ok := d.engines[id]; !ok {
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
		if _, err := d.get("spaces", id); err != nil {
			return nil, err
		}
	}
	skills, err := parseList(input["skills"])
	if err != nil {
		return nil, bad("skills must contain strings")
	}
	canLead, _ := input["can_lead"].(bool)
	memory, ok := input["memory_on"].(bool)
	return object{"name": name, "role": role, "soul": soul, "engine_id": id, "access": access,
		"space_ids": append([]string{}, spaces...), "skills": append([]string{}, skills...), "can_lead": canLead,
		"memory_on": !ok || memory, "color": stringValue(input["color"])}, nil
}

func (d *daemon) patchSpace(w http.ResponseWriter, r *http.Request, _ string) error {
	return d.patchRecord(w, r, "spaces", r.PathValue("space_id"), d.spaceInput)
}

func (d *daemon) patchAgent(w http.ResponseWriter, r *http.Request, _ string) error {
	return d.patchRecord(w, r, "agents", r.PathValue("agent_id"), d.agentInput)
}

func (d *daemon) patchRecord(w http.ResponseWriter, r *http.Request, table, id string, validate func(object) (object, error)) error {
	patch, err := body(w, r)
	if err != nil {
		return err
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	value, err := d.get(table, id)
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
	w.Header().Set("ETag", etag(fields))
	reply(w, 200, fields)
	return nil
}

func (d *daemon) archiveSpace(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	return d.changeRecords(w, "UPDATE spaces SET data=json_set(data,'$.archived_at',?) WHERE id=?", timestamp(), r.PathValue("space_id"))
}

func (d *daemon) deleteAgent(w http.ResponseWriter, r *http.Request, _ string) error {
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
	return d.changeRecords(w, "DELETE FROM agents WHERE id=?", id)
}

func (d *daemon) detachSource(w http.ResponseWriter, r *http.Request, _ string) error {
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

func (d *daemon) changeRecords(w http.ResponseWriter, query string, args ...any) error {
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

func (d *daemon) addWorktree(ctx context.Context, source object, branch, base string) (object, error) {
	repo := stringValue(source["path"])
	if strings.HasPrefix(branch, "-") {
		return nil, bad("Invalid Git branch name")
	}
	checked, err := git(ctx, repo, "check-ref-format", "--branch", branch)
	if err != nil || checked != branch {
		return nil, bad("Invalid Git branch name")
	}
	if base == "" {
		base = "refs/heads/" + stringValue(source["base_branch"])
	}
	sha, err := git(ctx, repo, "rev-parse", "--verify", "--end-of-options", base+"^{commit}")
	if err != nil {
		return nil, bad("from must resolve to a commit")
	}
	id := newID("wt")
	dir := filepath.Join(d.root, "worktrees", id)
	if err := os.MkdirAll(filepath.Dir(dir), 0o700); err != nil {
		return nil, err
	}
	if _, err := git(ctx, repo, "worktree", "add", "-b", branch, dir, sha); err != nil {
		return nil, conflict("Could not create a worktree. Check that the repo is available and that the branch is new")
	}
	return object{"id": id, "source_id": source["id"], "branch": branch, "path": dir, "state": "active", "base_sha": sha}, nil
}

func (d *daemon) rollbackWorktree(repo string, tree object) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if _, err := git(ctx, repo, "worktree", "remove", stringValue(tree["path"])); err != nil {
		d.log.Error("cleanup cancelled worktree", "error", err)
	} else if _, err := git(ctx, repo, "branch", "-D", "--", stringValue(tree["branch"])); err != nil {
		d.log.Error("cleanup cancelled branch", "error", err)
	}
}

func (d *daemon) createWorktree(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	source, err := d.get("sources", r.PathValue("source_id"))
	if err != nil {
		return err
	}
	if source["kind"] != "repo" {
		return bad("A worktree needs a repo source")
	}
	tree, err := d.addWorktree(r.Context(), source, stringValue(input["branch"]), stringValue(input["from"]))
	if err != nil {
		return err
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("INSERT INTO worktrees(id,parent,data) VALUES(?,?,?)", tree["id"], source["id"], encode(tree)); err != nil {
			return err
		}
		return emit(tx, "space:"+stringValue(source["space_id"]), "worktree.updated", tree)
	}); err != nil {
		d.rollbackWorktree(stringValue(source["path"]), tree)
		return err
	}
	reply(w, 201, tree)
	return nil
}

func (d *daemon) removeWorktree(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	id := r.PathValue("worktree_id")
	tree, err := d.get("worktrees", id)
	if err != nil {
		return err
	}
	var used int
	if err := d.db.QueryRow("SELECT count(*) FROM sessions WHERE json_extract(data,'$.worktree_id')=?", id).Scan(&used); err != nil {
		return err
	}
	if used != 0 {
		return conflict("The worktree is attached to an existing session")
	}
	source, err := d.get("sources", stringValue(tree["source_id"]))
	if err != nil {
		return err
	}
	if _, err := git(r.Context(), stringValue(source["path"]), "worktree", "remove", stringValue(tree["path"])); err != nil {
		return conflict("Could not remove the worktree. Check for uncommitted changes")
	}
	return d.changeRecords(w, "DELETE FROM worktrees WHERE id=?", id)
}
