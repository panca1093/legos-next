package handlers

import (
	"context"
	"database/sql"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"

	"factory/internal/git"
	"factory/internal/store"
)

func (d *Server) listBranches(w http.ResponseWriter, r *http.Request, _ string) error {
	source, err := d.db.Get("sources", r.PathValue("source_id"))
	if err != nil {
		return err
	}
	if source["kind"] != "repo" {
		return bad("Branches need a repo source")
	}
	names, err := git.Run(r.Context(), stringValue(source["path"]), "for-each-ref", "--format=%(refname:strip=2)", "refs/heads/")
	if err != nil {
		return conflict("Could not list local branches. Check that the repo is available")
	}
	active, _ := git.Run(r.Context(), stringValue(source["path"]), "symbolic-ref", "--quiet", "--short", "HEAD")
	rows, err := d.db.Query(`SELECT w.data FROM worktrees w WHERE w.parent=?
		AND json_extract(w.data,'$.state')='active'
		AND coalesce(json_extract(w.data,'$.external'),0)=0
		AND NOT EXISTS(SELECT 1 FROM goals WHERE json_extract(data,'$.candidate.worktree_id')=w.id)`, source["id"])
	if err != nil {
		return err
	}
	defer rows.Close()
	worktrees := map[string]string{}
	for rows.Next() {
		tree, err := store.ReadObject(rows)
		if err != nil {
			return err
		}
		worktrees[stringValue(tree["branch"])] = stringValue(tree["id"])
	}
	if err := rows.Err(); err != nil {
		return err
	}
	items := []object{}
	for _, name := range strings.Fields(names) {
		item := object{"name": name}
		if id := worktrees[name]; id != "" {
			item["worktree_id"] = id
		}
		items = append(items, item)
	}
	reply(w, 200, object{"items": items, "current_branch": active})
	return nil
}

func worktreeDirectory(ctx context.Context, tree object) (string, error) {
	if tree["state"] != "active" {
		return "", conflict("The worktree is no longer available")
	}
	dir := stringValue(tree["path"])
	if tree["external"] == true {
		current, err := git.Run(ctx, dir, "symbolic-ref", "--quiet", "--short", "HEAD")
		if err != nil || current != tree["branch"] {
			return "", conflict("Check out " + stringValue(tree["branch"]) + " before continuing this session")
		}
	}
	return dir, nil
}

func (d *Server) addWorktree(ctx context.Context, source object, branch, base string) (object, error) {
	repo := stringValue(source["path"])
	if strings.HasPrefix(branch, "-") {
		return nil, bad("Invalid Git branch name")
	}
	checked, err := git.Run(ctx, repo, "check-ref-format", "--branch", branch)
	if err != nil || checked != branch {
		return nil, bad("Invalid Git branch name")
	}
	if base == "" {
		base = "refs/heads/" + stringValue(source["base_branch"])
	}
	sha, err := git.Run(ctx, repo, "rev-parse", "--verify", "--end-of-options", base+"^{commit}")
	if err != nil {
		return nil, bad("from must resolve to a commit")
	}
	id := newID("wt")
	dir := filepath.Join(d.root, "worktrees", id)
	if err := os.MkdirAll(filepath.Dir(dir), 0o700); err != nil {
		return nil, err
	}
	if _, err := git.Run(ctx, repo, "worktree", "add", "-b", branch, dir, sha); err != nil {
		return nil, conflict("Could not create a worktree. Check that the repo is available and that the branch is new")
	}
	return object{"id": id, "source_id": source["id"], "branch": branch, "path": dir, "state": "active", "base_sha": sha}, nil
}

func (d *Server) rollbackWorktree(repo string, tree object) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if _, err := git.Run(ctx, repo, "worktree", "remove", stringValue(tree["path"])); err != nil {
		d.log.Error("cleanup cancelled worktree", "error", err)
	} else if _, err := git.Run(ctx, repo, "branch", "-D", "--", stringValue(tree["branch"])); err != nil {
		d.log.Error("cleanup cancelled branch", "error", err)
	}
}

func (d *Server) createWorktree(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	source, err := d.db.Get("sources", r.PathValue("source_id"))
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

func (d *Server) removeWorktree(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	id := r.PathValue("worktree_id")
	tree, err := d.db.Get("worktrees", id)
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
	if tree["external"] == true {
		return d.changeRecords(w, "DELETE FROM worktrees WHERE id=?", id)
	}
	source, err := d.db.Get("sources", stringValue(tree["source_id"]))
	if err != nil {
		return err
	}
	if _, err := git.Run(r.Context(), stringValue(source["path"]), "worktree", "remove", stringValue(tree["path"])); err != nil {
		return conflict("Could not remove the worktree. Check for uncommitted changes")
	}
	return d.changeRecords(w, "DELETE FROM worktrees WHERE id=?", id)
}
