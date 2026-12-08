package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
	"unicode/utf8"

	"factory/internal/acp"
)

func (d *Server) registerSkillStudio(handle func(string, bool, endpoint)) {
	handle("PUT /skills/{slug}", true, d.editSkill)
	handle("GET /skills/{slug}/versions/{hash}/files", true, d.skillFiles)
	handle("POST /skills/{slug}/versions/{hash}/restore", true, d.restoreSkill)
	handle("GET /skills/{slug}/inputs", true, d.listSkillInputs)
	handle("POST /skills/{slug}/inputs", true, d.saveSkillInput)
	handle("PUT /skills/{slug}/inputs/{input_id}", true, d.saveSkillInput)
	handle("DELETE /skills/{slug}/inputs/{input_id}", true, d.deleteSkillInput)
	handle("POST /skills/{slug}/test", true, d.testSkill)
	handle("POST /skills/{slug}/compare", true, d.compareSkill)
}

// editSkill takes {files:{path:text}} as the skill's complete tree and stores it as a new version.
func (d *Server) editSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	files, _ := input["files"].(map[string]any)
	meta, _ := files["SKILL.md"].(string)
	if name, _ := skillMeta(meta); slugOf(name) != r.PathValue("slug") {
		return bad("files.SKILL.md must have frontmatter whose name makes the slug " + r.PathValue("slug"))
	}
	stage, err := os.MkdirTemp("", "legos-edit-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(stage)
	for rel, content := range files {
		text, ok := content.(string)
		if !ok || !filepath.IsLocal(rel) || filepath.ToSlash(filepath.Clean(rel)) != rel {
			return bad("files must map canonical relative paths inside the skill to text: " + rel)
		}
		mode := os.FileMode(0o600)
		if strings.HasPrefix(filepath.ToSlash(rel), "scripts/") {
			mode = 0o700
		}
		if err := os.MkdirAll(filepath.Join(stage, filepath.Dir(rel)), 0o700); err != nil {
			return err
		}
		if err := os.WriteFile(filepath.Join(stage, rel), []byte(text), mode); err != nil {
			return err
		}
	}
	version, created, err := d.addSkill(r.Context(), stage, object{"kind": "edit"})
	if err != nil {
		return err
	}
	status := 201
	if !created {
		status = 200
		if version, err = d.promoteSkill(stringValue(version["slug"]), stringValue(version["hash"])); err != nil {
			return err
		}
	}
	reply(w, status, version)
	return nil
}

// promoteSkill makes a stored version the newest by moving its seq past the others; its row, files and hash never change.
func (d *Server) promoteSkill(slug, hash string) (object, error) {
	res, err := d.db.Exec("UPDATE skill_versions SET seq=(SELECT max(seq)+1 FROM skill_versions) WHERE slug=? AND hash=? AND seq<(SELECT max(seq) FROM skill_versions WHERE slug=?)", slug, hash, slug)
	if err != nil {
		return nil, err
	}
	rows, err := d.db.Query("SELECT "+skillColumns+" FROM skill_versions WHERE slug=? AND hash=?", slug, hash)
	if err != nil {
		return nil, err
	}
	items, err := scanSkills(rows)
	if err != nil || len(items) == 0 {
		return nil, errors.Join(err, sql.ErrNoRows)
	}
	if n, _ := res.RowsAffected(); n > 0 {
		d.recordActivity("", "you", "skill.restored", "skill", slug+"@"+hash, nil)
	}
	return items[0], nil
}

func (d *Server) restoreSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	version, err := d.promoteSkill(r.PathValue("slug"), r.PathValue("hash"))
	if err != nil {
		return err
	}
	reply(w, 200, version)
	return nil
}

func (d *Server) requireSkill(slug string) error {
	var one int
	return d.db.QueryRow("SELECT 1 FROM skill_versions WHERE slug=? LIMIT 1", slug).Scan(&one)
}

func (d *Server) skillInput(slug, id string) (object, error) {
	var name, text, created, updated string
	err := d.db.QueryRow("SELECT name,text,created_at,updated_at FROM skill_inputs WHERE slug=? AND id=?", slug, id).Scan(&name, &text, &created, &updated)
	return object{"id": id, "slug": slug, "name": name, "text": text, "created_at": created, "updated_at": updated}, err
}

func (d *Server) listSkillInputs(w http.ResponseWriter, r *http.Request, _ string) error {
	slug := r.PathValue("slug")
	if err := d.requireSkill(slug); err != nil {
		return err
	}
	rows, err := d.db.Query("SELECT id FROM skill_inputs WHERE slug=? ORDER BY created_at, id", slug)
	if err != nil {
		return err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return err
		}
		ids = append(ids, id)
	}
	rows.Close()
	items := []object{}
	for _, id := range ids {
		item, err := d.skillInput(slug, id)
		if err != nil {
			return err
		}
		items = append(items, item)
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) saveSkillInput(w http.ResponseWriter, r *http.Request, _ string) error {
	slug, id := r.PathValue("slug"), r.PathValue("input_id")
	if err := d.requireSkill(slug); err != nil {
		return err
	}
	input, err := body(w, r)
	if err != nil {
		return err
	}
	name, text := strings.TrimSpace(stringValue(input["name"])), stringValue(input["text"])
	if name == "" || len([]rune(name)) > 200 || strings.TrimSpace(text) == "" || len([]rune(text)) > 20000 {
		return bad("Expected a name (up to 200 characters) and text (up to 20000)")
	}
	status, now := 200, timestamp()
	if id == "" {
		id, status = newID("sin"), 201
		_, err = d.db.Exec("INSERT INTO skill_inputs(id,slug,name,text,created_at,updated_at) VALUES(?,?,?,?,?,?)", id, slug, name, text, now, now)
	} else {
		var res sql.Result
		if res, err = d.db.Exec("UPDATE skill_inputs SET name=?,text=?,updated_at=? WHERE slug=? AND id=?", name, text, now, slug, id); err == nil {
			if n, _ := res.RowsAffected(); n == 0 {
				err = sql.ErrNoRows
			}
		}
	}
	if err != nil {
		return err
	}
	item, err := d.skillInput(slug, id)
	if err != nil {
		return err
	}
	reply(w, status, item)
	return nil
}

func (d *Server) deleteSkillInput(w http.ResponseWriter, r *http.Request, _ string) error {
	res, err := d.db.Exec("DELETE FROM skill_inputs WHERE slug=? AND id=?", r.PathValue("slug"), r.PathValue("input_id"))
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n == 0 {
		return sql.ErrNoRows
	}
	w.WriteHeader(204)
	return nil
}

// skillVersionRef resolves a stored version for the agent; "" means the latest.
func (d *Server) skillVersionRef(agentID, slug, hash string) (skillRef, error) {
	ref := skillRef{Slug: slug}
	err := d.db.QueryRow("SELECT hash,name,trust FROM skill_versions WHERE slug=? AND (?='' OR hash=?) ORDER BY seq DESC LIMIT 1", slug, hash, hash).Scan(&ref.Hash, &ref.Name, &ref.Trust)
	if err != nil {
		return ref, err
	}
	err = d.db.QueryRow("SELECT EXISTS(SELECT 1 FROM skill_confirmations WHERE agent_id=? AND slug=? AND hash=?)", agentID, slug, ref.Hash).Scan(&ref.Confirmed)
	return ref, err
}

type skillTest struct {
	agent object
	e     acp.Engine
	text  string
}

func (d *Server) skillTestSetup(input object, slug string) (skillTest, error) {
	t := skillTest{text: stringValue(input["text"])}
	if err := d.requireSkill(slug); err != nil {
		return t, err
	}
	agent, err := d.db.Get("agents", stringValue(input["agent_id"]))
	if err != nil {
		return t, err
	}
	if id := stringValue(input["input_id"]); id != "" {
		saved, err := d.skillInput(slug, id)
		if err != nil {
			return t, err
		}
		t.text = stringValue(saved["text"])
	}
	if strings.TrimSpace(t.text) == "" || len([]rune(t.text)) > 20000 {
		return t, bad("Expected input_id or text (up to 20000 characters)")
	}
	e, ok := d.engines[stringValue(agent["engine_id"])]
	switch {
	case !ok:
		return t, problem{502, "engine_error", "The agent's engine is not registered"}
	case !e.ReadOnly:
		return t, problem{422, "engine_unsupported", e.Name + " has no read-only mode, so it cannot run a skill test"}
	}
	if _, err := exec.LookPath(e.Command); err != nil {
		return t, problem{502, "engine_error", "The selected engine executable is missing"}
	}
	t.agent, t.e = agent, e
	return t, nil
}

// run executes one prompt in a throwaway empty folder with only ref delivered; nothing is kept but the run row.
func (t skillTest) run(ctx context.Context, d *Server, ref skillRef) (object, error) {
	cwd, err := os.MkdirTemp("", "legos-scratch-")
	if err != nil {
		return nil, err
	}
	defer os.RemoveAll(cwd)
	id, agentID := newID("skt"), stringValue(t.agent["id"])
	live, _, err := d.startEngineWith(ctx, t.e, cwd, id, agentID, nil, true, []skillRef{ref})
	if err != nil {
		return nil, err
	}
	defer live.close()
	stats, text := newTurnStats(), strings.Builder{}
	incoming := func(msg acp.Message) error {
		switch msg.Method {
		case "session/update":
			var update struct {
				SessionID string `json:"sessionId"`
				Update    object
			}
			if err := json.Unmarshal(msg.Params, &update); err != nil {
				return err
			}
			if update.SessionID != live.native {
				return nil
			}
			stats.observe(update.Update)
			if content, _ := update.Update["content"].(map[string]any); update.Update["sessionUpdate"] == "agent_message_chunk" {
				text.WriteString(stringValue(content["text"]))
			}
			return nil
		case "session/request_permission":
			if len(msg.ID) == 0 {
				return nil
			}
			var request struct {
				Options []struct {
					ID   string `json:"optionId"`
					Kind string `json:"kind"`
				} `json:"options"`
			}
			result := object{"outcome": object{"outcome": "cancelled"}}
			if json.Unmarshal(msg.Params, &request) == nil {
				for _, option := range request.Options {
					if strings.HasPrefix(option.Kind, "reject") {
						result = object{"outcome": object{"outcome": "selected", "optionId": option.ID}}
						break
					}
				}
			}
			return live.peer.Write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
		}
		return live.peer.Reject(msg)
	}
	prompt := "Agent: " + stringValue(t.agent["name"]) + " (" + stringValue(t.agent["role"]) + ")\n" + stringValue(t.agent["soul"]) +
		"\nThis is a skill test in an empty scratch folder. Do not edit files or run commands.\n\n" + t.text
	result, err := live.peer.Call(ctx, "session/prompt", object{"sessionId": live.native, "prompt": []object{{"type": "text", "text": prompt}}}, incoming)
	runID, saveErr := d.saveTurn(stats, live, "", id, agentID, "skill_test", result, err)
	if saveErr != nil {
		return nil, saveErr
	}
	if err != nil {
		return nil, problem{502, "engine_error", "The test turn failed: " + err.Error()}
	}
	var outcome struct {
		Reason string `json:"stopReason"`
		Usage  any    `json:"usage"`
	}
	if err := json.Unmarshal(result, &outcome); err != nil {
		return nil, problem{502, "engine_error", "The engine returned an invalid turn result"}
	}
	return object{"slug": ref.Slug, "hash": ref.Hash, "delivered": ref.delivered(), "text": text.String(),
		"stop_reason": outcome.Reason, "usage": outcome.Usage, "run_id": runID}, nil
}

func (d *Server) testSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	slug := r.PathValue("slug")
	test, err := d.skillTestSetup(input, slug)
	if err != nil {
		return err
	}
	ref, err := d.skillVersionRef(stringValue(input["agent_id"]), slug, stringValue(input["hash"]))
	if err != nil {
		return err
	}
	ctx, cancel, err := d.scratchContext(r.Context(), 15*time.Minute)
	if err != nil {
		return err
	}
	defer cancel()
	out, err := test.run(ctx, d, ref)
	if err != nil {
		return err
	}
	reply(w, 200, out)
	return nil
}

// compareSkill runs the same input once per version, one after the other, each in its own scratch session.
func (d *Server) compareSkill(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	slug := r.PathValue("slug")
	test, err := d.skillTestSetup(input, slug)
	if err != nil {
		return err
	}
	if stringValue(input["a"]) == "" || stringValue(input["b"]) == "" {
		return bad("Expected version hashes a and b")
	}
	refs := map[string]skillRef{}
	for _, key := range []string{"a", "b"} {
		if refs[key], err = d.skillVersionRef(stringValue(input["agent_id"]), slug, stringValue(input[key])); err != nil {
			return err
		}
	}
	ctx, cancel, err := d.scratchContext(r.Context(), 30*time.Minute)
	if err != nil {
		return err
	}
	defer cancel()
	out := object{}
	for _, key := range []string{"a", "b"} {
		if out[key], err = test.run(ctx, d, refs[key]); err != nil {
			return err
		}
	}
	reply(w, 200, out)
	return nil
}

// scratchContext ends with the request or the daemon; the returned cancel also releases the worker slot Close waits on.
func (d *Server) scratchContext(parent context.Context, limit time.Duration) (context.Context, func(), error) {
	d.mu.Lock()
	if d.ctx.Err() != nil {
		d.mu.Unlock()
		return nil, nil, problem{503, "unavailable", "The daemon is shutting down"}
	}
	d.workers.Add(1)
	d.mu.Unlock()
	ctx, cancel := context.WithTimeout(parent, limit)
	stop := context.AfterFunc(d.ctx, cancel)
	return ctx, func() { stop(); cancel(); d.workers.Done() }, nil
}

const skillFileLimit = 128 << 10

// skillFiles returns a stored version's text files so a client can edit it; others are listed in skipped.
func (d *Server) skillFiles(w http.ResponseWriter, r *http.Request, _ string) error {
	slug, hash := r.PathValue("slug"), r.PathValue("hash")
	if err := d.db.QueryRow("SELECT 1 FROM skill_versions WHERE slug=? AND hash=?", slug, hash).Scan(new(int)); err != nil {
		return err
	}
	root := filepath.Join(d.root, "skills", slug, hash)
	files, skipped := object{}, []string{}
	err := filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return err
		}
		rel, _ := filepath.Rel(root, path)
		rel = filepath.ToSlash(rel)
		data, err := os.ReadFile(path)
		if err != nil || !entry.Type().IsRegular() || len(data) > skillFileLimit || !utf8.Valid(data) {
			skipped = append(skipped, rel)
			return nil
		}
		files[rel] = string(data)
		return nil
	})
	if err != nil {
		return err
	}
	reply(w, 200, object{"slug": slug, "hash": hash, "files": files, "skipped": skipped})
	return nil
}
