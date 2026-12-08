package handlers

import (
	"context"
	"crypto/sha256"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"

	"factory/internal/git"
)

const skillMaxBytes = 20 << 20

var (
	commitHash  = regexp.MustCompile(`^[0-9a-f]{40}$`)
	nonSlug     = regexp.MustCompile(`[^a-z0-9]+`)
	gitURLStart = regexp.MustCompile(`^(https://|ssh://|file://|git@)`)
)

const skillColumns = "slug,hash,name,description,trust,source,created_at"

func (d *Server) registerSkills(handle func(string, bool, endpoint)) {
	handle("GET /skills", true, d.listSkills)
	handle("POST /skills/import", true, d.importSkill)
	handle("GET /skills/{slug}", true, d.getSkill)
	d.registerSkillStudio(handle)
	handle("GET /skills/{slug}/versions/{hash}", true, d.getSkillVersion)
	handle("GET /agents/{agent_id}/skills", true, d.agentSkillList)
	handle("POST /agents/{agent_id}/skills/{slug}/confirm", true, d.confirmSkill)
}

func scanSkills(rows *sql.Rows) ([]object, error) {
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		var slug, hash, name, description, trust, source, created string
		if err := rows.Scan(&slug, &hash, &name, &description, &trust, &source, &created); err != nil {
			return nil, err
		}
		items = append(items, object{"slug": slug, "hash": hash, "name": name, "description": description, "trust": trust, "source": json.RawMessage(source), "created_at": created})
	}
	return items, rows.Err()
}

func (d *Server) listSkills(w http.ResponseWriter, _ *http.Request, _ string) error {
	rows, err := d.db.Query("SELECT " + skillColumns + " FROM skill_versions WHERE seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug) ORDER BY slug")
	if err != nil {
		return err
	}
	items, err := scanSkills(rows)
	if err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) getSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	rows, err := d.db.Query("SELECT "+skillColumns+" FROM skill_versions WHERE slug=? ORDER BY seq DESC", r.PathValue("slug"))
	if err != nil {
		return err
	}
	versions, err := scanSkills(rows)
	if err != nil {
		return err
	}
	if len(versions) == 0 {
		return sql.ErrNoRows
	}
	reply(w, 200, object{"slug": versions[0]["slug"], "latest": versions[0], "versions": versions})
	return nil
}

func (d *Server) getSkillVersion(w http.ResponseWriter, r *http.Request, _ string) error {
	rows, err := d.db.Query("SELECT "+skillColumns+" FROM skill_versions WHERE slug=? AND hash=?", r.PathValue("slug"), r.PathValue("hash"))
	if err != nil {
		return err
	}
	items, err := scanSkills(rows)
	if err != nil {
		return err
	}
	if len(items) == 0 {
		return sql.ErrNoRows
	}
	reply(w, 200, items[0])
	return nil
}

// importSkill takes {path} (absolute folder) or {git_url, commit} (40-hex pin).
func (d *Server) importSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	src, source := stringValue(input["path"]), object{"kind": "folder", "path": stringValue(input["path"])}
	if url := stringValue(input["git_url"]); url != "" {
		commit := stringValue(input["commit"])
		if !gitURLStart.MatchString(url) || !commitHash.MatchString(commit) {
			return bad("git_url must be https, ssh or file and commit a full 40-character SHA")
		}
		clone, err := os.MkdirTemp("", "legos-skill-")
		if err != nil {
			return err
		}
		defer os.RemoveAll(clone)
		if _, err := git.Run(r.Context(), "", "clone", "--quiet", "--no-checkout", "--", url, clone); err != nil {
			return bad("Could not clone the repository")
		}
		if _, err := git.Run(r.Context(), clone, "checkout", "--quiet", "--detach", commit); err != nil {
			return bad("The commit is not in the repository")
		}
		src, source = clone, object{"kind": "git", "url": url, "commit": commit}
	} else if !filepath.IsAbs(src) {
		return bad("Provide an absolute folder path, or git_url with commit")
	}
	version, created, err := d.addSkill(r.Context(), src, source)
	if err != nil {
		return err
	}
	status := 200
	if created {
		status = 201
	}
	reply(w, status, version)
	return nil
}

func (d *Server) addSkill(ctx context.Context, src string, source object) (object, bool, error) {
	library := filepath.Join(d.root, "skills")
	if err := os.MkdirAll(library, 0o700); err != nil {
		return nil, false, err
	}
	stage, err := os.MkdirTemp(library, ".import-")
	if err != nil {
		return nil, false, err
	}
	defer os.RemoveAll(stage)
	if err := copySkill(src, stage); err != nil {
		return nil, false, err
	}
	meta, err := os.ReadFile(filepath.Join(stage, "SKILL.md"))
	if err != nil {
		return nil, false, bad("SKILL.md is required")
	}
	name, description := skillMeta(string(meta))
	slug := slugOf(name)
	if slug == "" || description == "" {
		return nil, false, bad("SKILL.md needs frontmatter with name and description")
	}
	hash, trust, err := hashSkill(stage)
	if err != nil {
		return nil, false, err
	}
	dest := filepath.Join(library, slug, hash)
	if _, err := os.Stat(dest); err != nil {
		if err := os.MkdirAll(filepath.Dir(dest), 0o700); err != nil {
			return nil, false, err
		}
		if err := os.Rename(stage, dest); err != nil && !dirExists(dest) {
			return nil, false, err
		}
	}
	version := object{"slug": slug, "hash": hash, "name": name, "description": description, "trust": trust, "source": source, "created_at": timestamp()}
	res, err := d.db.Exec("INSERT OR IGNORE INTO skill_versions(slug,hash,name,description,trust,source,created_at) VALUES(?,?,?,?,?,?,?)",
		slug, hash, name, description, trust, encode(source), version["created_at"])
	if err != nil {
		return nil, false, err
	}
	if n, _ := res.RowsAffected(); n == 0 {
		rows, err := d.db.Query("SELECT "+skillColumns+" FROM skill_versions WHERE slug=? AND hash=?", slug, hash)
		if err != nil {
			return nil, false, err
		}
		items, err := scanSkills(rows)
		if err != nil || len(items) == 0 {
			return nil, false, errors.Join(err, sql.ErrNoRows)
		}
		return items[0], false, nil
	}
	action := "skill.imported"
	if source["kind"] == "edit" {
		action = "skill.edited"
	}
	d.recordActivity("", "you", action, "skill", slug+"@"+hash, object{"trust": trust})
	return version, true, nil
}

func slugOf(name string) string {
	return strings.Trim(nonSlug.ReplaceAllString(strings.ToLower(name), "-"), "-")
}

func dirExists(path string) bool {
	info, err := os.Stat(path)
	return err == nil && info.IsDir()
}

// copySkill copies src into dst as plain files; a symlink may only point at a file inside src.
func copySkill(src, dst string) error {
	root, err := filepath.EvalSymlinks(src)
	if err != nil || !dirExists(root) {
		return bad("path must be an existing folder")
	}
	var total int64
	return filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(root, path)
		if rel == "." {
			return nil
		}
		if entry.IsDir() {
			if entry.Name() == ".git" {
				return filepath.SkipDir
			}
			return os.MkdirAll(filepath.Join(dst, rel), 0o700)
		}
		real := path
		if entry.Type()&fs.ModeSymlink != 0 {
			if real, err = filepath.EvalSymlinks(path); err != nil {
				return bad("Broken symlink: " + rel)
			}
			if inside, _ := filepath.Rel(root, real); inside == ".." || strings.HasPrefix(inside, ".."+string(filepath.Separator)) {
				return bad("Symlink leaves the skill folder: " + rel)
			}
		}
		info, err := os.Stat(real)
		if err != nil || !info.Mode().IsRegular() {
			return bad("Only regular files and folders are allowed: " + rel)
		}
		if total += info.Size(); total > skillMaxBytes {
			return bad("Skill folder is larger than 20 MiB")
		}
		mode := fs.FileMode(0o600)
		if info.Mode()&0o111 != 0 {
			mode = 0o700
		}
		in, err := os.Open(real)
		if err != nil {
			return err
		}
		defer in.Close()
		out, err := os.OpenFile(filepath.Join(dst, rel), os.O_CREATE|os.O_EXCL|os.O_WRONLY, mode)
		if err != nil {
			return err
		}
		if _, err := io.Copy(out, in); err != nil {
			out.Close()
			return err
		}
		return out.Close()
	})
}

// hashSkill returns the folder's content hash and its trust: exec unless every file is markdown.
func hashSkill(dir string) (string, string, error) {
	h, trust := sha256.New(), "text"
	err := filepath.WalkDir(dir, func(path string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return err
		}
		rel, _ := filepath.Rel(dir, path)
		info, err := entry.Info()
		if err != nil {
			return err
		}
		runnable := info.Mode()&0o111 != 0
		if runnable || !strings.EqualFold(filepath.Ext(rel), ".md") || strings.HasPrefix(rel, "scripts"+string(filepath.Separator)) {
			trust = "exec"
		}
		data, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		fmt.Fprintf(h, "%s\x00%t\x00%d\x00", filepath.ToSlash(rel), runnable, len(data))
		h.Write(data)
		return nil
	})
	return fmt.Sprintf("%x", h.Sum(nil))[:16], trust, err
}

func skillMeta(text string) (name, description string) {
	lines := strings.Split(strings.ReplaceAll(text, "\r\n", "\n"), "\n")
	if strings.TrimSpace(lines[0]) != "---" {
		return "", ""
	}
	for i := 1; i < len(lines) && strings.TrimSpace(lines[i]) != "---"; i++ {
		key, value, ok := strings.Cut(lines[i], ":")
		if !ok || key != strings.TrimSpace(key) {
			continue
		}
		value = strings.Trim(strings.TrimSpace(value), `"'`)
		if strings.HasPrefix(value, ">") || strings.HasPrefix(value, "|") {
			var folded []string
			for ; i+1 < len(lines) && strings.HasPrefix(lines[i+1], " "); i++ {
				folded = append(folded, strings.TrimSpace(lines[i+1]))
			}
			value = strings.Join(folded, " ")
		}
		switch key {
		case "name":
			name = value
		case "description":
			description = value
		}
	}
	return name, description
}

type skillRef struct {
	Slug, Hash, Name, Trust string
	Confirmed               bool
}

func (s skillRef) delivered() bool { return s.Trust == "text" || s.Confirmed }

func (s skillRef) view() object {
	return object{"slug": s.Slug, "hash": s.Hash, "name": s.Name, "trust": s.Trust, "confirmed": s.Confirmed, "delivered": s.delivered()}
}

// agentSkills resolves the agent's `slug` (latest) and `slug@hash` entries; entries not in the library are ignored.
func (d *Server) agentSkills(agentID string) ([]skillRef, error) {
	agent, err := d.db.Get("agents", agentID)
	if err != nil {
		return nil, err
	}
	entries, _ := parseList(agent["skills"])
	var refs []skillRef
	for _, entry := range entries {
		slug, hash, _ := strings.Cut(entry, "@")
		ref := skillRef{Slug: slug}
		err := d.db.QueryRow("SELECT hash,name,trust FROM skill_versions WHERE slug=? AND (?='' OR hash=?) ORDER BY seq DESC LIMIT 1", slug, hash, hash).Scan(&ref.Hash, &ref.Name, &ref.Trust)
		if errors.Is(err, sql.ErrNoRows) {
			continue
		}
		if err != nil {
			return nil, err
		}
		if err := d.db.QueryRow("SELECT EXISTS(SELECT 1 FROM skill_confirmations WHERE agent_id=? AND slug=? AND hash=?)", agentID, ref.Slug, ref.Hash).Scan(&ref.Confirmed); err != nil {
			return nil, err
		}
		refs = append(refs, ref)
	}
	return refs, nil
}

func (d *Server) skillDirs(refs []skillRef) []string {
	var dirs []string
	for _, ref := range refs {
		dirs = append(dirs, filepath.Join(d.root, "skills", ref.Slug, ref.Hash))
	}
	return dirs
}

func (d *Server) agentSkillList(w http.ResponseWriter, r *http.Request, _ string) error {
	refs, err := d.agentSkills(r.PathValue("agent_id"))
	if err != nil {
		return err
	}
	items := []object{}
	for _, ref := range refs {
		items = append(items, ref.view())
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) confirmSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	agentID := r.PathValue("agent_id")
	refs, err := d.agentSkills(agentID)
	if err != nil {
		return err
	}
	for _, ref := range refs {
		if ref.Slug != r.PathValue("slug") {
			continue
		}
		if _, err := d.db.Exec("INSERT OR IGNORE INTO skill_confirmations(agent_id,slug,hash) VALUES(?,?,?)", agentID, ref.Slug, ref.Hash); err != nil {
			return err
		}
		ref.Confirmed = true
		d.recordActivity("", "you", "agent.skill_confirmed", "agent", agentID, object{"skill": ref.Slug + "@" + ref.Hash})
		reply(w, 200, ref.view())
		return nil
	}
	return sql.ErrNoRows
}

// skillListing reports, per selected skill, whether it was delivered and the engine lists it as a command.
func skillListing(refs []skillRef, commands any) []object {
	listed := map[string]bool{}
	names, _ := commands.([]string)
	for _, n := range names {
		listed[strings.ToLower(strings.TrimPrefix(n, "/"))] = true
	}
	items := []object{}
	for _, ref := range refs {
		items = append(items, object{"slug": ref.Slug, "hash": ref.Hash, "delivered": ref.delivered(),
			"listed": ref.delivered() && (listed[ref.Slug] || listed[strings.ToLower(ref.Name)])})
	}
	return items
}
