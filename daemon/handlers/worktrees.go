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
)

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
	d.mu.Lock()
	defer d.mu.Unlock()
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
	source, err := d.db.Get("sources", stringValue(tree["source_id"]))
	if err != nil {
		return err
	}
	if _, err := git.Run(r.Context(), stringValue(source["path"]), "worktree", "remove", stringValue(tree["path"])); err != nil {
		return conflict("Could not remove the worktree. Check for uncommitted changes")
	}
	return d.changeRecords(w, "DELETE FROM worktrees WHERE id=?", id)
}
