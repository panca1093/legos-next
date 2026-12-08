package handlers

import (
	"factory/internal/acp"
	"factory/internal/git"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func writeSkill(t *testing.T, name, body string, extra map[string]string) string {
	t.Helper()
	dir := t.TempDir()
	extra["SKILL.md"] = "---\nname: " + name + "\ndescription: Does " + name + " things\n---\n" + body
	for rel, content := range extra {
		path := filepath.Join(dir, rel)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		mode := os.FileMode(0o644)
		if strings.HasPrefix(rel, "scripts/") {
			mode = 0o755
		}
		if err := os.WriteFile(path, []byte(content), mode); err != nil {
			t.Fatal(err)
		}
	}
	return dir
}

func TestSkillImportIsIdempotentAndVersioned(t *testing.T) {
	d, call := newAPI(t)
	dir := writeSkill(t, "Code Review", "v1", map[string]string{"references/a.md": "a"})
	first := call("POST", "/skills/import", object{"path": dir}, 201)
	if first["slug"] != "code-review" || first["trust"] != "text" {
		t.Fatalf("import = %v", first)
	}
	if again := call("POST", "/skills/import", object{"path": dir}, 200); again["hash"] != first["hash"] {
		t.Fatalf("re-import changed the hash: %v", again)
	}
	if err := os.WriteFile(filepath.Join(dir, "references", "a.md"), []byte("changed"), 0o644); err != nil {
		t.Fatal(err)
	}
	second := call("POST", "/skills/import", object{"path": dir}, 201)
	if second["hash"] == first["hash"] {
		t.Fatal("changed content kept the hash")
	}
	old, err := os.ReadFile(filepath.Join(d.root, "skills", "code-review", stringValue(first["hash"]), "references", "a.md"))
	if err != nil || string(old) != "a" {
		t.Fatalf("old version not preserved: %q %v", old, err)
	}
	got := call("GET", "/skills/code-review", nil, 200)
	if got["latest"].(map[string]any)["hash"] != second["hash"] || len(got["versions"].([]any)) != 2 {
		t.Fatalf("skill = %v", got)
	}
	call("GET", "/skills/code-review/versions/"+stringValue(first["hash"]), nil, 200)
	if items := call("GET", "/skills", nil, 200)["items"].([]any); len(items) != 1 {
		t.Fatalf("list = %v", items)
	}
}

func TestSkillImportRejectsEscapesAndBadFrontmatter(t *testing.T) {
	_, call := newAPI(t)
	outside := filepath.Join(t.TempDir(), "secret.txt")
	if err := os.WriteFile(outside, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	dir := writeSkill(t, "Leaky", "body", map[string]string{})
	if err := os.Symlink(outside, filepath.Join(dir, "link.md")); err != nil {
		t.Fatal(err)
	}
	call("POST", "/skills/import", object{"path": dir}, 400)
	if err := os.Remove(filepath.Join(dir, "link.md")); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("SKILL.md", filepath.Join(dir, "inside.md")); err != nil {
		t.Fatal(err)
	}
	call("POST", "/skills/import", object{"path": dir}, 201)
	empty := t.TempDir()
	call("POST", "/skills/import", object{"path": empty}, 400)
	if err := os.WriteFile(filepath.Join(empty, "SKILL.md"), []byte("---\nname: x\n---\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	call("POST", "/skills/import", object{"path": empty}, 400)
	call("POST", "/skills/import", object{"git_url": "https://example.com/r.git", "commit": "main"}, 400)
}

func newSkillAgent(t *testing.T, call func(method, path string, input any, want int) object, skills ...string) string {
	t.Helper()
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "skills": skills}, 201)
	return stringValue(agent["id"])
}

func skillTurn(t *testing.T, d *Server, call func(method, path string, input any, want int) object, agentID, space string) {
	t.Helper()
	session := call("POST", "/spaces/"+space+"/sessions", object{"mode": "none", "lead_agent_id": agentID}, 201)
	url := "/sessions/" + stringValue(session["id"])
	call("POST", url+"/messages", object{"text": "go"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "ok") && chatIdle(d)
	})
}

func runsOf(t *testing.T, call func(method, path string, input any, want int) object, agentID string, n int) []any {
	t.Helper()
	var runs []any
	eventually(t, func() bool {
		runs, _ = call("GET", "/runs?agent_id="+agentID, nil, 200)["items"].([]any)
		return len(runs) == n
	})
	return runs
}

func TestExecSkillWaitsForConfirmationAndRunNamesVersions(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"text": "ok"}}}})
	log := filepath.Join(t.TempDir(), "new.log")
	t.Setenv("LEGOS_FAKE_NEW_LOG", log)
	d, call := newAPI(t)
	text := call("POST", "/skills/import", object{"path": writeSkill(t, "Notes", "n", map[string]string{})}, 201)
	exec := call("POST", "/skills/import", object{"path": writeSkill(t, "Deploy", "d", map[string]string{"scripts/run.sh": "#!/bin/sh\n"})}, 201)
	if exec["trust"] != "exec" {
		t.Fatalf("scripts/ must make a skill exec: %v", exec)
	}
	space := stringValue(call("POST", "/spaces", object{"name": "s"}, 201)["id"])
	agentID := newSkillAgent(t, call, "notes@"+stringValue(text["hash"]), "deploy", "free-text")
	delivered := func() map[string]bool {
		out := map[string]bool{}
		for _, s := range call("GET", "/agents/"+agentID+"/skills", nil, 200)["items"].([]any) {
			out[stringValue(s.(map[string]any)["slug"])] = s.(map[string]any)["delivered"] == true
		}
		return out
	}
	if got := delivered(); len(got) != 2 || !got["notes"] || got["deploy"] {
		t.Fatalf("before confirm = %v", got)
	}
	skillTurn(t, d, call, agentID, space)
	data, _ := os.ReadFile(log)
	if !strings.Contains(string(data), "skills/notes/"+stringValue(text["hash"])) || strings.Contains(string(data), "skills/deploy") {
		t.Fatalf("session/new before confirm = %s", data)
	}
	call("POST", "/agents/"+agentID+"/skills/deploy/confirm", nil, 200)
	call("POST", "/agents/"+agentID+"/skills/other/confirm", nil, 404)
	skillTurn(t, d, call, agentID, space)
	data, _ = os.ReadFile(log)
	if !strings.Contains(string(data), "skills/deploy/"+stringValue(exec["hash"])) {
		t.Fatalf("session/new after confirm = %s", data)
	}
	for _, r := range runsOf(t, call, agentID, 2) {
		slugs := encode(r.(map[string]any)["skills"])
		if strings.Contains(slugs, "deploy") {
			if !strings.Contains(slugs, stringValue(exec["hash"])) || !strings.Contains(slugs, stringValue(text["hash"])) {
				t.Fatalf("run skills = %s", slugs)
			}
		} else if strings.Contains(slugs, "deploy") || !strings.Contains(slugs, stringValue(text["hash"])) {
			t.Fatalf("run skills = %s", slugs)
		}
	}
}

func TestEngineSwapKeepsSkills(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"text": "ok"}}}})
	d, call := newAPI(t)
	skill := call("POST", "/skills/import", object{"path": writeSkill(t, "Notes", "n", map[string]string{})}, 201)
	d.engines["eng_other"] = acp.Engine{Key: "other", Name: "Other", Command: d.engines["eng_fake"].Command, Args: d.engines["eng_fake"].Args, ReadOnly: true}
	space := stringValue(call("POST", "/spaces", object{"name": "s"}, 201)["id"])
	agentID := newSkillAgent(t, call, "notes")
	call("POST", "/agents/"+agentID+"/chat/messages", object{"text": "/engine eng_other"}, 202)
	agent := call("GET", "/agents/"+agentID, nil, 200)
	if agent["engine_id"] != "eng_other" || encode(agent["skills"]) != `["notes"]` {
		t.Fatalf("agent after swap = %v", agent)
	}
	skillTurn(t, d, call, agentID, space)
	run := runsOf(t, call, agentID, 1)[0].(map[string]any)
	if run["engine"] != "eng_other" || !strings.Contains(encode(run["skills"]), stringValue(skill["hash"])) {
		t.Fatalf("run = %v", run)
	}
}

func TestEngineTestReportsListedSkills(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"text": "ok"}}}})
	d, call := newAPI(t)
	call("POST", "/skills/import", object{"path": writeSkill(t, "Notes", "n", map[string]string{})}, 201)
	call("POST", "/skills/import", object{"path": writeSkill(t, "Deploy", "d", map[string]string{"scripts/run.sh": "#!/bin/sh\n"})}, 201)
	agentID := newSkillAgent(t, call, "notes", "deploy")
	skills := func() string {
		return encode(call("POST", "/engines/eng_fake/test", object{"agent_id": agentID}, 200)["skills"])
	}
	got := skills()
	if !strings.Contains(got, `"delivered":true`) || !strings.Contains(got, `"listed":true`) || strings.Count(got, `"delivered":false`) != 1 {
		t.Fatalf("skills = %s", got)
	}
	t.Setenv("LEGOS_FAKE_COMMANDS", "unrelated")
	if got := skills(); strings.Contains(got, `"listed":true`) {
		t.Fatalf("engine did not list the skill: %s", got)
	}
	eventually(t, func() bool { return chatIdle(d) })
}

func TestSkillImportFromPinnedGitCommit(t *testing.T) {
	_, call := newAPI(t)
	repo := writeSkill(t, "Pinned", "v1", map[string]string{})
	run := func(args ...string) string {
		t.Helper()
		out, err := git.Run(t.Context(), repo, append([]string{"-c", "user.name=t", "-c", "user.email=t@t"}, args...)...)
		if err != nil {
			t.Fatal(err)
		}
		return out
	}
	run("init", "-q")
	run("add", ".")
	run("commit", "-q", "-m", "v1")
	commit := run("rev-parse", "HEAD")
	got := call("POST", "/skills/import", object{"git_url": "file://" + repo, "commit": commit}, 201)
	if got["slug"] != "pinned" || got["source"].(map[string]any)["commit"] != commit {
		t.Fatalf("import = %v", got)
	}
	call("POST", "/skills/import", object{"git_url": "file://" + repo, "commit": strings.Repeat("0", 40)}, 400)
}
