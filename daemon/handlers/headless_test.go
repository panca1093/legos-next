package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"factory/internal/acp"
	"factory/internal/store"
	"factory/internal/stream"
	"factory/routes"
	"factory/testdata/fakeengine"
	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"
)

func TestHeadlessApproval(t *testing.T) {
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
	defer db.Close()
	d := New(t.Context(), db, filepath.Join(root, "node"), []acp.Engine{
		{Key: "fake", Name: "Fake", Command: executable, Args: []string{"-test.run=^TestFakeACP$"}},
		{Key: "second", Name: "Second", Command: executable, Args: []string{"-test.run=^TestFakeACP$"}},
	})
	defer d.Close()
	handler, err := routes.New(d.Register)
	if err != nil {
		t.Fatal(err)
	}
	server := httptest.NewServer(handler)
	defer server.Close()
	token := ""
	request := func(method, path string, input any, key string, want int) object {
		t.Helper()
		var payload io.Reader
		if input != nil {
			payload = bytes.NewBufferString(encode(input))
		}
		ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
		defer cancel()
		req, err := http.NewRequestWithContext(ctx, method, server.URL+"/api/v1"+path, payload)
		if err != nil {
			t.Fatal(err)
		}
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("Authorization", "Bearer "+token)
		if method == "PATCH" {
			req.Header.Set("If-Match", key)
		} else {
			req.Header.Set("Idempotency-Key", key)
		}
		resp, err := server.Client().Do(req)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		data, err := io.ReadAll(resp.Body)
		if err != nil {
			t.Fatal(err)
		}
		if resp.StatusCode != want {
			t.Fatalf("%s %s: got %d, want %d: %s", method, path, resp.StatusCode, want, data)
		}
		var value object
		if len(data) > 0 && json.Unmarshal(data, &value) != nil {
			t.Fatalf("invalid JSON response: %s", data)
		}
		return value
	}
	runGit := func(dir string, args ...string) {
		t.Helper()
		cmd := exec.Command("git", append([]string{"-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=" + os.DevNull}, args...)...)
		cmd.Dir = dir
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, output)
		}
	}
	repo := filepath.Join(root, "repo")
	if err := os.Mkdir(repo, 0o700); err != nil {
		t.Fatal(err)
	}
	repo, err = filepath.EvalSymlinks(repo)
	if err != nil {
		t.Fatal(err)
	}
	runGit(repo, "init", "-b", "main")
	if err := os.WriteFile(filepath.Join(repo, "probe.txt"), []byte("worktree fixture"), 0o600); err != nil {
		t.Fatal(err)
	}
	runGit(repo, "add", "probe.txt")
	runGit(repo, "commit", "-m", "Fixture")

	request("GET", "/engines", nil, "", 401)
	code, _, err := d.NewPairingCode("daemon")
	if err != nil {
		t.Fatal(err)
	}
	paired := request("POST", "/pair", object{"code": code, "device_name": "fixture", "platform": "cli"}, "", 201)
	token = stringValue(paired["token"])
	registered := request("GET", "/engines/eng_fake", nil, "", 200)
	if registered["id"] != "eng_fake" {
		t.Fatalf("missing engine ID: %v", registered)
	}
	space := request("POST", "/spaces", object{"name": "fixture"}, "", 201)
	spaceURL := "/spaces/" + stringValue(space["id"])
	agent := request("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, "", 201)
	source := request("POST", spaceURL+"/sources", object{"kind": "repo", "name": "repo", "path": repo}, "", 201)
	agentURL := "/agents/" + stringValue(agent["id"])
	request("PATCH", agentURL, object{"soul": "careful"}, "stale", 412)
	agent = request("PATCH", agentURL, object{"soul": "careful", "engine_id": "eng_second"}, etag(agent), 200)
	if agent["soul"] != "careful" || agent["engine_id"] != "eng_second" {
		t.Fatal("agent update was not persisted")
	}
	standalone := request("POST", "/sources/"+stringValue(source["id"])+"/worktrees", object{"branch": "temporary"}, "", 201)
	standalonePath := stringValue(standalone["path"])
	request("DELETE", "/worktrees/"+stringValue(standalone["id"]), nil, "", 204)
	if _, err := os.Stat(standalonePath); !os.IsNotExist(err) {
		t.Fatalf("worktree path still exists after removal: %v", err)
	}
	session := request("POST", spaceURL+"/sessions", object{"mode": "branch", "source_id": source["id"], "lead_agent_id": agent["id"]}, "", 201)
	sessionID := stringValue(session["id"])
	sessionURL := "/sessions/" + sessionID
	wt := request("GET", "/worktrees/"+stringValue(session["worktree_id"]), nil, "", 200)
	if _, err := os.Stat(filepath.Join(stringValue(wt["path"]), "probe.txt")); err != nil {
		t.Fatal(err)
	}

	ctx, cancel := context.WithTimeout(t.Context(), 15*time.Second)
	defer cancel()
	wsURL := strings.Replace(server.URL, "http", "ws", 1) + "/api/v1/stream"
	headers := http.Header{"Authorization": []string{"Bearer " + token}}
	connect := func() *websocket.Conn {
		t.Helper()
		socket, _, err := websocket.Dial(ctx, wsURL, &websocket.DialOptions{HTTPHeader: headers})
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { socket.CloseNow() })
		for _, op := range []object{{"op": "subscribe", "topics": []string{"session:" + sessionID}}, {"op": "resume", "after": 0}, {"op": "hello"}} {
			if err := wsjson.Write(ctx, socket, op); err != nil {
				t.Fatal(err)
			}
		}
		return socket
	}
	socket := connect()
	input := object{"text": "@Kai Show me the approval flow"}
	original := request("POST", sessionURL+"/messages", input, "turn-1", 202)
	retry := request("POST", sessionURL+"/messages", input, "turn-1", 202)
	if encode(retry) != encode(original) {
		t.Fatal("idempotent retry changed its response")
	}
	request("POST", sessionURL+"/messages", object{"text": "different"}, "turn-1", 409)

	var approvalID string
	var chunks strings.Builder
	var lastSeq int64
	for {
		var event stream.Event
		if err := wsjson.Read(ctx, socket, &event); err != nil {
			t.Fatal(err)
		}
		if event.Op != "event" {
			continue
		}
		if event.Seq <= lastSeq {
			t.Fatal("stream events out of order")
		}
		lastSeq = event.Seq
		var value object
		if err := json.Unmarshal(event.Data, &value); err != nil {
			t.Fatal(err)
		}
		if event.Type == "permission.requested" {
			approvalID = stringValue(value["id"])
			url := "/permissions/" + approvalID + "/answer"
			request("POST", url, object{"option_id": "invalid"}, "", 400)
			answer := request("POST", url, object{"option_id": "yes"}, "", 200)
			if answer["selected_option_id"] != "yes" {
				t.Fatalf("missing selected permission option: %v", answer)
			}
			request("POST", url, object{"option_id": "no"}, "", 409)
		}
		if event.Type == "message.delta" {
			chunks.WriteString(stringValue(value["append"]))
		}
		if event.Type == "message.completed" {
			break
		}
	}
	if approvalID == "" || chunks.String() != "Ready. Approved." {
		t.Fatalf("missing approval or output: %s %q", approvalID, chunks.String())
	}
	socket.CloseNow()
	replay := connect()
	for {
		var event stream.Event
		if err := wsjson.Read(ctx, replay, &event); err != nil {
			t.Fatal(err)
		}
		if event.Type == "permission.resolved" {
			break
		}
	}
	replay.CloseNow()
	var needs int
	if err := db.QueryRow(`SELECT COUNT(*) FROM events WHERE topic='needs' AND type IN ('permission.requested','permission.resolved')
		AND coalesce(json_extract(data,'$.id'),json_extract(data,'$.permission_id'))=?`, approvalID).Scan(&needs); err != nil || needs != 2 {
		t.Fatalf("needs topic has %d permission events: %v", needs, err)
	}
	eventually(t, func() bool { return request("GET", sessionURL, nil, "", 200)["busy"] == false })
	request("POST", sessionURL+"/messages", object{"text": "again"}, "turn-2", 202)
	eventually(t, func() bool {
		return strings.Contains(encode(request("GET", sessionURL+"/messages", nil, "", 200)), "Turn 2.")
	})
	eventually(t, func() bool {
		var spawns, turns int
		return db.QueryRow("SELECT count(*) FROM spans WHERE name='spawn'").Scan(&spawns) == nil && spawns == 1 &&
			db.QueryRow("SELECT count(*) FROM spans WHERE name='turn'").Scan(&turns) == nil && turns == 2
	})
	history := request("GET", sessionURL+"/messages", nil, "", 200)
	if !strings.Contains(encode(history), "Ready. Approved.") {
		t.Fatal("streamed response was not durable")
	}
	eventually(t, func() bool {
		var frames, spans int
		return db.QueryRow("SELECT count(*) FROM frames").Scan(&frames) == nil && frames > 0 &&
			db.QueryRow("SELECT count(*) FROM spans WHERE name='permission_wait'").Scan(&spans) == nil && spans == 1
	})
}

func eventually(t *testing.T, ok func() bool) {
	t.Helper()
	for deadline := time.Now().Add(3 * time.Second); time.Now().Before(deadline); time.Sleep(20 * time.Millisecond) {
		if ok() {
			return
		}
	}
	t.Fatal("condition not met in time")
}

func TestFakeACP(t *testing.T) {
	if os.Getenv("LEGOS_TEST_ENGINE") == "1" {
		fakeengine.Run()
	}
}
