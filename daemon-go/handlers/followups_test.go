package handlers

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"factory/internal/acp"
	"factory/internal/store"
	"factory/routes"
)

func newAPI(t *testing.T) (*Server, func(method, path string, input any, want int) object) {
	t.Helper()
	t.Setenv("LEGOS_TEST_ENGINE", "1")
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	db, err := store.Open(filepath.Join(root, "node", "legos.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	d := New(t.Context(), db, filepath.Join(root, "node"), []acp.Engine{{Key: "fake", Name: "Fake", Command: executable, Args: []string{"-test.run=^TestFakeACP$"}, ReadOnly: true}})
	t.Cleanup(d.Close)
	handler, err := routes.New(d.Register)
	if err != nil {
		t.Fatal(err)
	}
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	d.MCPURL = server.URL + "/mcp"
	token := ""
	call := func(method, path string, input any, want int) object {
		t.Helper()
		var payload io.Reader
		if input != nil {
			payload = bytes.NewBufferString(encode(input))
		}
		req, err := http.NewRequestWithContext(t.Context(), method, server.URL+"/api/v1"+path, payload)
		if err != nil {
			t.Fatal(err)
		}
		req.Header.Set("Authorization", "Bearer "+token)
		req.Header.Set("Idempotency-Key", newID("key"))
		resp, err := server.Client().Do(req)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		data, _ := io.ReadAll(resp.Body)
		if resp.StatusCode != want {
			t.Fatalf("%s %s: got %d, want %d: %s", method, path, resp.StatusCode, want, data)
		}
		var value object
		if len(data) > 0 {
			_ = json.Unmarshal(data, &value)
		}
		return value
	}
	code, _, err := d.NewPairingCode("daemon")
	if err != nil {
		t.Fatal(err)
	}
	token = stringValue(call("POST", "/pair", object{"code": code, "device_name": "fixture", "platform": "cli"}, 201)["token"])
	return d, call
}

func TestFrameIngestSurvivesDatabaseStall(t *testing.T) {
	d, _ := newAPI(t)
	hold, err := d.db.Begin()
	if err != nil {
		t.Fatal(err)
	}
	time.AfterFunc(time.Second, func() { hold.Rollback() })
	timings := make([]time.Duration, 0, 2000)
	for range 2000 {
		start := time.Now()
		d.frame("ses_stall", "in", acp.Message{Method: "session/update"}, 64)
		timings = append(timings, time.Since(start))
	}
	slices.Sort(timings)
	if p99 := timings[len(timings)*99/100]; p99 > time.Millisecond {
		t.Fatalf("ingest p99 %v, want < 1ms", p99)
	}
	eventually(t, func() bool {
		var n int
		return d.db.QueryRow("SELECT count(*) FROM frames WHERE session_id='ses_stall'").Scan(&n) == nil && n == 2000
	})
}

func TestPermissionAnswerDuringWorktreeCreation(t *testing.T) {
	d, call := newAPI(t)
	realGit, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	repo := fixtureRepo(t, realGit)
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)
	source := call("POST", "/spaces/"+stringValue(space["id"])+"/sources", object{"kind": "repo", "name": "r", "path": repo}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	value := object{"id": "prm_test", "session_id": session["id"], "state": "pending"}
	if _, err := d.db.Exec("INSERT INTO permissions(id,session_id,state,data) VALUES('prm_test',?,'pending',?)", session["id"], encode(value)); err != nil {
		t.Fatal(err)
	}
	d.permissions["prm_test"] = &approval{options: map[string]bool{"yes": true}, done: make(chan object, 1)}

	shim := t.TempDir()
	script := "#!/bin/sh\ncase \"$*\" in *\"worktree add\"*) sleep 1;; esac\nexec " + realGit + " \"$@\"\n"
	if err := os.WriteFile(filepath.Join(shim, "git"), []byte(script), 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", shim+string(os.PathListSeparator)+os.Getenv("PATH"))

	created := make(chan struct{})
	go func() {
		defer close(created)
		call("POST", "/sources/"+stringValue(source["id"])+"/worktrees", object{"branch": "slow"}, 201)
	}()
	time.Sleep(200 * time.Millisecond)
	start := time.Now()
	call("POST", "/permissions/prm_test/answer", object{"option_id": "yes"}, 200)
	if took := time.Since(start); took > 50*time.Millisecond {
		t.Fatalf("permission answer took %v while a worktree was being created, want < 50ms", took)
	}
	select {
	case <-created:
	case <-time.After(5 * time.Second):
		t.Fatal("worktree creation did not finish")
	}
}

func TestPairMultipleDevices(t *testing.T) {
	d, call := newAPI(t)
	second := call("POST", "/pairing-codes", nil, 201)
	code := stringValue(second["code"])
	if code == "" || stringValue(second["qr_payload"]) == "" {
		t.Fatalf("missing pairing code: %v", second)
	}
	pair := object{"code": code, "device_name": "phone", "platform": "android"}
	call("POST", "/pair", pair, 201)
	call("POST", "/pair", pair, 400)
	call("POST", "/pair", object{"code": "nope", "device_name": "x", "platform": "cli"}, 400)
	if _, err := d.db.Exec("UPDATE pairing_codes SET expires_at=1"); err != nil {
		t.Fatal(err)
	}
	expired, _, err := d.NewPairingCode("cli")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := d.db.Exec("UPDATE pairing_codes SET expires_at=1"); err != nil {
		t.Fatal(err)
	}
	call("POST", "/pair", object{"code": expired, "device_name": "late", "platform": "cli"}, 400)
	if devices := call("GET", "/devices", nil, 200); len(devices["items"].([]any)) != 2 {
		t.Fatalf("want 2 paired devices: %v", devices)
	}
}

func fixtureRepo(t *testing.T, git string) string {
	t.Helper()
	repo, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(repo, "probe.txt"), []byte("fixture"), 0o600); err != nil {
		t.Fatal(err)
	}
	for _, args := range [][]string{{"init", "-b", "main"}, {"add", "probe.txt"}, {"-c", "user.name=F", "-c", "user.email=f@example.invalid", "-c", "commit.gpgsign=false", "commit", "-m", "init"}} {
		cmd := exec.Command(git, args...)
		cmd.Dir = repo
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
	}
	return repo
}

func TestTextAnswersOnlyOpenPermission(t *testing.T) {
	_, call := newAPI(t)
	git, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	spaceURL := "/spaces/" + stringValue(space["id"])
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)
	source := call("POST", spaceURL+"/sources", object{"kind": "repo", "name": "r", "path": fixtureRepo(t, git)}, 201)
	session := call("POST", spaceURL+"/sessions", object{"mode": "branch", "source_id": source["id"], "lead_agent_id": agent["id"]}, 201)
	url := "/sessions/" + stringValue(session["id"])
	call("POST", url+"/messages", object{"text": "@Kai go"}, 202)
	var permission string
	eventually(t, func() bool {
		if items := call("GET", "/permissions", nil, 200)["items"].([]any); len(items) == 1 {
			permission = stringValue(items[0].(map[string]any)["id"])
		}
		return permission != ""
	})
	answer := call("POST", url+"/messages", object{"text": "Yes."}, 202)
	if answer["answered_card"] != permission || len(answer["routed_to"].([]any)) != 0 {
		t.Fatalf("text did not answer the open card: %v", answer)
	}
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "Ready. Approved.")
	})
}
