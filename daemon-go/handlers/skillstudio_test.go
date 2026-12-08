package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func skillFiles(name, body string, extra object) object {
	files := object{"SKILL.md": "---\nname: " + name + "\ndescription: Does things\n---\n" + body}
	for k, v := range extra {
		files[k] = v
	}
	return object{"files": files}
}

func TestSkillEditKeepsOldVersionAndRestoreKeepsHistory(t *testing.T) {
	d, call := newAPI(t)
	v1 := call("PUT", "/skills/notes", skillFiles("Notes", "one", object{"references/a.md": "a"}), 201)
	v2 := call("PUT", "/skills/notes", skillFiles("Notes", "two", nil), 201)
	if v1["hash"] == v2["hash"] || call("PUT", "/skills/notes", skillFiles("Notes", "two", nil), 200)["hash"] != v2["hash"] {
		t.Fatalf("edit hashes: %v %v", v1, v2)
	}
	old, err := os.ReadFile(filepath.Join(d.root, "skills", "notes", stringValue(v1["hash"]), "SKILL.md"))
	if err != nil || !strings.HasSuffix(string(old), "one") {
		t.Fatalf("old version changed: %q %v", old, err)
	}
	latest := func() any { return call("GET", "/skills/notes", nil, 200)["latest"].(map[string]any)["hash"] }
	if latest() != v2["hash"] {
		t.Fatal("v2 should be latest")
	}
	call("POST", "/skills/notes/versions/"+stringValue(v1["hash"])+"/restore", nil, 200)
	got := call("GET", "/skills/notes", nil, 200)
	if latest() != v1["hash"] || len(got["versions"].([]any)) != 2 {
		t.Fatalf("after restore = %v", got)
	}
	if _, err := os.Stat(filepath.Join(d.root, "skills", "notes", stringValue(v2["hash"]), "SKILL.md")); err != nil {
		t.Fatal("v2 files lost")
	}
	call("POST", "/skills/notes/versions/ffffffffffffffff/restore", nil, 404)
	eventually(t, func() bool {
		acts := encode(call("GET", "/activity", nil, 200))
		return strings.Contains(acts, "skill.edited") && strings.Contains(acts, "skill.restored")
	})
}

func TestSkillEditRejectsInvalidFiles(t *testing.T) {
	_, call := newAPI(t)
	call("PUT", "/skills/notes", object{"files": object{"references/a.md": "a"}}, 400)
	call("PUT", "/skills/notes", skillFiles("Notes", "x", object{"../escape.md": "x"}), 400)
	call("PUT", "/skills/notes", skillFiles("Notes", "x", object{"/abs.md": "x"}), 400)
	call("PUT", "/skills/notes", skillFiles("Notes", "x", object{"a.md": 7}), 400)
	call("PUT", "/skills/other", skillFiles("Notes", "x", nil), 400)
	if exec := call("PUT", "/skills/notes", skillFiles("Notes", "x", object{"scripts/run.sh": "#!/bin/sh\n"}), 201); exec["trust"] != "exec" {
		t.Fatalf("scripts/ must be exec: %v", exec)
	}
}

func TestSkillInputsCRUD(t *testing.T) {
	_, call := newAPI(t)
	call("GET", "/skills/notes/inputs", nil, 404)
	call("PUT", "/skills/notes", skillFiles("Notes", "x", nil), 201)
	in := call("POST", "/skills/notes/inputs", object{"name": "Short", "text": "summarise"}, 201)
	path := "/skills/notes/inputs/" + stringValue(in["id"])
	call("POST", "/skills/notes/inputs", object{"name": "", "text": "x"}, 400)
	if up := call("PUT", path, object{"name": "Long", "text": "summarise more"}, 200); up["name"] != "Long" || up["text"] != "summarise more" {
		t.Fatalf("update = %v", up)
	}
	if items := call("GET", "/skills/notes/inputs", nil, 200)["items"].([]any); len(items) != 1 {
		t.Fatalf("items = %v", items)
	}
	call("DELETE", path, nil, 204)
	call("DELETE", path, nil, 404)
	call("PUT", path, object{"name": "n", "text": "t"}, 404)
}

func TestSkillCompareRunsTwoVersionsInScratch(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"skills": true}, {"write": object{"Path": "leak.txt", "Content": "x"}}, {"usage": object{"totalTokens": 7}}}}})
	log := filepath.Join(t.TempDir(), "new.log")
	t.Setenv("LEGOS_FAKE_NEW_LOG", log)
	d, call := newAPI(t)
	v1 := call("PUT", "/skills/notes", skillFiles("Notes", "one", nil), 201)
	v2 := call("PUT", "/skills/notes", skillFiles("Notes", "two", nil), 201)
	in := call("POST", "/skills/notes/inputs", object{"name": "S", "text": "hello"}, 201)
	agentID := newSkillAgent(t, call)
	got := call("POST", "/skills/notes/compare", object{"agent_id": agentID, "input_id": in["id"], "a": v1["hash"], "b": v2["hash"]}, 200)
	for key, v := range map[string]object{"a": v1, "b": v2} {
		side := got[key].(map[string]any)
		if side["hash"] != v["hash"] || !strings.Contains(stringValue(side["text"]), "skills/notes/"+stringValue(v["hash"])) ||
			side["stop_reason"] != "end_turn" || encode(side["usage"]) != `{"totalTokens":7}` {
			t.Fatalf("%s = %v", key, side)
		}
	}
	runs := runsOf(t, call, agentID, 2)
	hashes := encode(runs)
	if !strings.Contains(hashes, stringValue(v1["hash"])) || !strings.Contains(hashes, stringValue(v2["hash"])) || !strings.Contains(hashes, "skill_test") {
		t.Fatalf("runs = %s", hashes)
	}
	if spaces := call("GET", "/spaces", nil, 200)["items"].([]any); len(spaces) != 0 {
		t.Fatalf("scratch created a space: %v", spaces)
	}
	data, _ := os.ReadFile(log)
	for _, line := range strings.Split(strings.TrimSpace(string(data)), "\n") {
		var params struct{ Cwd string }
		if json.Unmarshal([]byte(line), &params) != nil || params.Cwd == "" {
			t.Fatalf("session/new = %s", line)
		}
		if _, err := os.Stat(params.Cwd); err == nil || strings.HasPrefix(params.Cwd, d.root) {
			t.Fatalf("scratch %s survived or sits in the data dir", params.Cwd)
		}
	}
	call("POST", "/skills/notes/compare", object{"agent_id": agentID, "text": "hello", "a": v1["hash"]}, 400)
	call("POST", "/skills/notes/test", object{"agent_id": agentID}, 400)
	call("POST", "/skills/notes/test", object{"agent_id": "agt_none", "text": "hi"}, 404)
}

func TestSkillTestDoesNotDeliverExecBeforeConfirm(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"skills": true}}}})
	_, call := newAPI(t)
	v := call("PUT", "/skills/deploy", skillFiles("Deploy", "d", object{"scripts/run.sh": "#!/bin/sh\n"}), 201)
	agentID := newSkillAgent(t, call, "deploy")
	run := func() object {
		return call("POST", "/skills/deploy/test", object{"agent_id": agentID, "text": "go", "hash": v["hash"]}, 200)
	}
	if got := run(); got["delivered"] != false || strings.Contains(stringValue(got["text"]), "skills/deploy") {
		t.Fatalf("exec delivered before confirm: %v", got)
	}
	call("POST", "/agents/"+agentID+"/skills/deploy/confirm", nil, 200)
	if got := run(); got["delivered"] != true || !strings.Contains(stringValue(got["text"]), "skills/deploy/"+stringValue(v["hash"])) {
		t.Fatalf("exec not delivered after confirm: %v", got)
	}
}

func TestSkillFilesRoundTripToEdit(t *testing.T) {
	_, call := newAPI(t)
	v1 := call("PUT", "/skills/notes", skillFiles("Notes", "one", object{"references/a.md": "a", "scripts/run.sh": "#!/bin/sh\n"}), 201)
	got := call("GET", "/skills/notes/versions/"+stringValue(v1["hash"])+"/files", nil, 200)
	files, _ := got["files"].(map[string]any)
	if len(files) != 3 || files["references/a.md"] != "a" {
		t.Fatalf("files = %v", got)
	}
	if again := call("PUT", "/skills/notes", object{"files": files}, 200); again["hash"] != v1["hash"] {
		t.Fatalf("round trip changed the hash: %v", again)
	}
	call("GET", "/skills/notes/versions/ffffffffffffffff/files", nil, 404)
}

func TestSkillEditRejectsNonCanonicalPaths(t *testing.T) {
	_, call := newAPI(t)
	for _, path := range []string{"references/./a.md", "references//a.md", "references/../a.md", "./a.md"} {
		call("PUT", "/skills/notes", skillFiles("Notes", "x", object{"references/a.md": "a", path: "b"}), 400)
	}
}

func TestSkillTestFailsWhenRunCannotBeStored(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"skills": true}}}})
	d, call := newAPI(t)
	v := call("PUT", "/skills/notes", skillFiles("Notes", "one", nil), 201)
	agentID := newSkillAgent(t, call)
	if _, err := d.db.Exec("DROP TABLE turn_runs"); err != nil {
		t.Fatal(err)
	}
	call("POST", "/skills/notes/test", object{"agent_id": agentID, "text": "hi", "hash": v["hash"]}, 500)
}

func TestSkillTestRefusedWhileShuttingDown(t *testing.T) {
	fakeScript(t, map[string]any{"Kai": [][]object{{{"skills": true}}}})
	d, call := newAPI(t)
	call("PUT", "/skills/notes", skillFiles("Notes", "one", nil), 201)
	agentID := newSkillAgent(t, call)
	d.stop()
	call("POST", "/skills/notes/test", object{"agent_id": agentID, "text": "hi"}, 503)
}
