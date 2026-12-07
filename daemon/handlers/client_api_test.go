package handlers

import (
	"context"
	"database/sql"

	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"factory/internal/git"
	"factory/internal/mcp"
)

func TestActiveCheckoutModelAndAttachments(t *testing.T) {
	d, call := newAPI(t)
	repo := fixtureRepo(t, "git")
	if _, err := git.Run(t.Context(), repo, "switch", "-c", "feature"); err != nil {
		t.Fatal(err)
	}
	space := call("POST", "/spaces", object{"name": "Active checkout"}, 201)
	base := "/spaces/" + stringValue(space["id"])
	lead := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	source := call("POST", base+"/sources", object{"kind": "repo", "name": "repo", "path": repo}, 201)
	sourcePath := "/sources/" + stringValue(source["id"])
	if branches := call("GET", sourcePath+"/branches", nil, 200); branches["current_branch"] != "feature" {
		t.Fatalf("wrong active branch: %v", branches)
	}
	input := object{"mode": "checkout", "source_id": source["id"], "branch": "feature", "lead_agent_id": lead["id"]}
	first := call("POST", base+"/sessions", input, 201)
	second := call("POST", base+"/sessions", input, 201)
	if first["id"] == second["id"] || first["worktree_id"] != second["worktree_id"] {
		t.Fatalf("wanted separate sessions on one checkout: %v %v", first, second)
	}
	listed, err := git.Run(t.Context(), repo, "worktree", "list", "--porcelain")
	if err != nil || strings.Count(listed, "worktree ") != 1 {
		t.Fatalf("expected no additional Git worktree: %q, %v", listed, err)
	}
	route := "/sessions/" + stringValue(first["id"])
	if models := call("GET", route+"/model", nil, 200); models["current_model_id"] != "small" {
		t.Fatalf("model options not read from ACP: %v", models)
	}
	if models := call("POST", route+"/model", object{"model_id": "large"}, 200); models["current_model_id"] != "large" {
		t.Fatalf("ACP model change not applied: %v", models)
	}
	client := d.takeLive(stringValue(first["id"]) + "/" + stringValue(lead["id"]))
	client.close()
	if models := call("GET", route+"/model", nil, 200); models["current_model_id"] != "large" {
		t.Fatalf("model choice lost when ACP engine restarted: %v", models)
	}
	file := attachmentInput{Name: "notes", Kind: "folder", Files: []attachmentFile{{"nested/note.txt", []byte("sample context")}}}
	result := call("POST", route+"/messages", object{"attachments": []attachmentInput{file}}, 202)
	message := result["message"].(map[string]any)
	msgID := stringValue(message["id"])
	path := filepath.Join(d.root, "attachments", msgID, "0", "notes", "nested", "note.txt")
	data, err := os.ReadFile(path)
	if err != nil || string(data) != "sample context" {
		t.Fatalf("folder attachment was not retained: %q, %v", data, err)
	}
	parts := message["parts"].([]any)
	if part := parts[1].(map[string]any); part["name"] != "notes" || part["type"] != "attachment" {
		t.Fatalf("attachment missing from message: %v", message)
	}
	file.Files[0].Path = "../note.txt"
	call("POST", route+"/messages", object{"attachments": []attachmentInput{file}}, 400)
	call("POST", route+"/stop", nil, 202)
	eventually(t, func() bool { return call("GET", route, nil, 200)["busy"] == false })
	if _, err := git.Run(t.Context(), repo, "switch", "main"); err != nil {
		t.Fatal(err)
	}
	call("POST", base+"/sessions", input, 409)
	call("GET", "/worktrees/"+stringValue(first["worktree_id"])+"/files", nil, 409)
	call("POST", route+"/messages", object{"text": "Do not run on the wrong branch"}, 409)
}

func TestToolFailureDetailsAndMessageOrder(t *testing.T) {
	fakeScript(t, map[string]any{"Rhea": [][]object{{
		{"text": "Checking workspace."},
		{"tool": object{"sessionUpdate": "tool_call", "toolCallId": "tool-1", "title": "cat missing.txt", "kind": "execute", "status": "in_progress"}},
		{"tool": object{"sessionUpdate": "tool_call_update", "toolCallId": "tool-1", "_meta": object{"terminal_output_delta": object{"data": "cat: missing.txt: No such file or directory\n"}}}},
		{"tool": object{"sessionUpdate": "tool_call_update", "toolCallId": "tool-1", "status": "failed", "rawOutput": object{"exit_code": 1}}},
		{"text": "The file was absent."},
	}}})
	_, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Tool failure fixture"}, 201)
	agent := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	route := "/sessions/" + stringValue(session["id"])
	call("POST", route+"/messages", object{"text": "Check the file"}, 202)
	eventually(t, func() bool { return call("GET", route, nil, 200)["busy"] == false })
	items := call("GET", route+"/messages", nil, 200)["items"].([]any)
	if len(items) != 4 {
		t.Fatalf("expected user then commentary, failed tool and reply: %v", items)
	}
	part := func(index int) map[string]any {
		return items[index].(map[string]any)["parts"].([]any)[0].(map[string]any)
	}
	if part(1)["text"] != "Checking workspace." || part(3)["text"] != "The file was absent." {
		t.Fatalf("text segments are out of order: %v", items)
	}
	tool := part(2)
	if tool["status"] != "failed" || tool["exit_code"] != float64(1) || tool["output"] != "cat: missing.txt: No such file or directory" {
		t.Fatalf("missing tool failure details: %v", tool)
	}
}

func TestStaleSavedModelDoesNotBlockTurn(t *testing.T) {
	fakeScript(t, map[string]any{"Rhea": [][]object{{{"text": "Still here."}}}})
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Stale model"}, 201)
	agent := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	route := "/sessions/" + stringValue(session["id"])
	stale := object{"id": "retired-model", "engine_id": "eng_fake", "agent_id": agent["id"]}
	if _, err := d.db.Exec("UPDATE sessions SET data=json_set(data,'$.model',json(?)) WHERE id=?", encode(stale), session["id"]); err != nil {
		t.Fatal(err)
	}
	call("POST", route+"/messages", object{"text": "Hello"}, 202)
	eventually(t, func() bool { return call("GET", route, nil, 200)["busy"] == false })
	items := call("GET", route+"/messages", nil, 200)["items"].([]any)
	if len(items) != 2 || items[1].(map[string]any)["parts"].([]any)[0].(map[string]any)["text"] != "Still here." {
		t.Fatalf("turn did not complete with stale saved model: %v", items)
	}
}

func TestSessionBranchSelectionReuseAndAutomaticTitle(t *testing.T) {
	_, call := newAPI(t)
	repo := fixtureRepo(t, "git")
	main, err := git.Run(t.Context(), repo, "rev-parse", "HEAD")
	if err != nil {
		t.Fatal(err)
	}
	for _, args := range [][]string{
		{"switch", "-c", "feature"},
		{"-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false", "commit", "--allow-empty", "-m", "Feature"},
	} {
		if _, err := git.Run(t.Context(), repo, args...); err != nil {
			t.Fatal(err)
		}
	}
	space := call("POST", "/spaces", object{"name": "Branch selection"}, 201)
	base := "/spaces/" + stringValue(space["id"])
	lead := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	source := call("POST", base+"/sources", object{"kind": "repo", "name": "repo", "path": repo, "base_branch": "HEAD"}, 201)
	sourcePath := "/sources/" + stringValue(source["id"])
	create := object{"mode": "branch", "source_id": source["id"], "lead_agent_id": lead["id"], "branch": "session/from-main", "from_branch": "main"}
	session := call("POST", base+"/sessions", create, 201)
	treeID := stringValue(session["worktree_id"])
	tree := call("GET", "/worktrees/"+treeID, nil, 200)
	if tree["base_sha"] != main {
		t.Fatalf("new checkout should start from main: %v", tree)
	}
	branches := map[string]string{}
	for _, item := range call("GET", sourcePath+"/branches", nil, 200)["items"].([]any) {
		row := item.(map[string]any)
		branches[stringValue(row["name"])] = stringValue(row["worktree_id"])
	}
	if len(branches) != 3 || branches["session/from-main"] != treeID {
		t.Fatalf("expected local branches and reusable worktree: %v", branches)
	}
	reused := call("POST", base+"/sessions", object{"mode": "reuse", "source_id": source["id"], "worktree_id": treeID, "lead_agent_id": lead["id"]}, 201)
	trees := call("GET", sourcePath+"/worktrees", nil, 200)["items"].([]any)
	if reused["worktree_id"] != treeID || reused["id"] == session["id"] || len(trees) != 1 {
		t.Fatalf("expected distinct session on the same worktree: %v, %v", reused, trees)
	}
	if current, err := git.Run(t.Context(), repo, "branch", "--show-current"); err != nil || current != "feature" {
		t.Fatalf("source checkout changed: %q, %v", current, err)
	}
	url := "/sessions/" + stringValue(reused["id"])
	call("POST", url+"/messages", object{"text": "  Review   repayment flow\nStart with the integration tests."}, 202)
	assertTitle := func(want string) {
		t.Helper()
		if got := call("GET", url, nil, 200)["title"]; got != want {
			t.Fatalf("title = %q, want %q", got, want)
		}
	}
	assertTitle("Review repayment flow")
	var approval string
	eventually(t, func() bool {
		items := call("GET", "/permissions", nil, 200)["items"].([]any)
		if len(items) == 1 {
			approval = stringValue(items[0].(map[string]any)["id"])
		}
		return approval != ""
	})
	call("POST", "/permissions/"+approval+"/answer", object{"option_id": "yes"}, 200)
	eventually(t, func() bool { return call("GET", url, nil, 200)["busy"] == false })
	call("POST", url+"/messages", object{"text": "Check the timeline too."}, 202)
	assertTitle("Review repayment flow")
}

func TestClientWorkspaceTreeHistoryAndSessionPatch(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Client fixture"}, 201)
	spaceID := stringValue(space["id"])
	base := "/spaces/" + spaceID
	lead := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	next := call("POST", "/agents", object{"name": "Kai", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	repo := call("POST", base+"/sources", object{"name": "repo", "kind": "repo", "path": fixtureRepo(t, "git")}, 201)
	session := call("POST", base+"/sessions", object{"mode": "branch", "source_id": repo["id"], "lead_agent_id": lead["id"]}, 201)
	sessionID := stringValue(session["id"])
	call("POST", base+"/sessions", object{"mode": "none", "lead_agent_id": lead["id"]}, 201)
	patch := call("PATCH", "/sessions/"+sessionID, object{"title": "Release review", "lead_agent_id": next["id"]}, 200)
	if patch["lead_agent_id"] != next["id"] {
		t.Fatalf("unexpected lead: %v", patch)
	}
	if _, err := d.db.Exec("UPDATE sessions SET data=json_set(data,'$.busy',json('true')) WHERE id=?", sessionID); err != nil {
		t.Fatal(err)
	}
	d.mu.Lock()
	d.turns[sessionID] = func() {}
	d.mu.Unlock()
	defer func() {
		d.mu.Lock()
		delete(d.turns, sessionID)
		d.mu.Unlock()
	}()
	patch = call("PATCH", "/sessions/"+sessionID, object{"title": "Release review"}, 200)
	persisted, err := d.db.Get("sessions", sessionID)
	if err != nil || patch["busy"] != true || persisted["busy"] != nil {
		t.Fatalf("busy must be live-only: response=%v persisted=%v error=%v", patch, persisted, err)
	}
	tree := call("GET", base+"/tree", nil, 200)
	repos := tree["repos"].([]any)
	loose := tree["loose_sessions"].([]any)
	if len(repos) != 1 || len(loose) != 1 {
		t.Fatalf("sessions were not grouped by worktree: %+v", tree)
	}
	dirs := repos[0].(map[string]any)["worktrees"].([]any)
	if len(dirs) != 1 || len(dirs[0].(map[string]any)["sessions"].([]any)) != 1 {
		t.Fatalf("expected one active worktree and one session: %v", dirs)
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		for _, text := range []string{"first message", "A unique deployment keyword", "last message"} {
			if err := addMessage(tx, newMessage(sessionID, object{"kind": "user"}, object{"type": "text", "text": text})); err != nil {
				return err
			}
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	items := call("GET", "/history?space_id="+spaceID+"&q=deployment", nil, 200)["items"].([]any)
	if len(items) != 1 || items[0].(map[string]any)["session_id"] != sessionID {
		t.Fatalf("history failed to find an older message: %v", items)
	}
	items = call("GET", "/sessions/"+sessionID+"/messages?latest=true&limit=2", nil, 200)["items"].([]any)
	if len(items) != 2 || !strings.Contains(encode(items[0]), "deployment keyword") || !strings.Contains(encode(items[1]), "last message") {
		t.Fatalf("latest messages out of order: %v", items)
	}
}

func TestPermissionRulesRequireExactStructuredCommand(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Approval fixture"}, 201)
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	agentID, sessionID := stringValue(agent["id"]), stringValue(session["id"])
	start := func(command string) <-chan object {
		result := make(chan object, 1)
		ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
		go func() {
			defer cancel()
			params := object{"sessionId": "fixture", "toolCall": object{"kind": "execute", "title": "Run tests", "rawInput": object{"command": command}},
				"options": []object{{"optionId": "allow", "kind": "allow_once"}, {"optionId": "reject", "kind": "reject_once"}}}
			result <- d.requestPermission(ctx, "", sessionID, agentID, "eng_fake", "", "fixture", json.RawMessage(encode(params)))
		}()
		return result
	}
	waitForApproval := func() string {
		var id string
		eventually(t, func() bool {
			pending := call("GET", "/permissions", nil, 200)["items"].([]any)
			if len(pending) == 0 {
				return false
			}
			id = stringValue(pending[0].(map[string]any)["id"])
			return id != ""
		})
		return id
	}
	first := start("go test ./...")
	id := waitForApproval()
	call("POST", "/permissions/"+id+"/answer", object{"option_id": "reject", "remember": true}, 400)
	call("POST", "/permissions/"+id+"/answer", object{"option_id": "allow", "remember": true}, 200)
	if (<-first)["outcome"].(object)["optionId"] != "allow" {
		t.Fatal("remembered approval did not resolve")
	}
	rules := call("GET", "/permission-rules", nil, 200)["items"].([]any)
	if len(rules) != 1 {
		t.Fatalf("expected one rule: %v", rules)
	}
	if (<-start("go test ./..."))["outcome"].(object)["optionId"] != "allow" {
		t.Fatal("identical command was not approved")
	}
	messages := call("GET", "/sessions/"+sessionID+"/messages?latest=true&limit=1", nil, 200)["items"].([]any)
	card := messages[0].(map[string]any)["parts"].([]any)[0].(map[string]any)
	var auto map[string]any
	for _, item := range call("GET", "/permissions?state=resolved", nil, 200)["items"].([]any) {
		record := item.(map[string]any)
		if record["id"] == card["ref"] {
			auto = record
			break
		}
	}
	if card["card"] != "permission" || auto["rule_id"] != rules[0].(map[string]any)["id"] || auto["state"] != "resolved" {
		t.Fatalf("automatic approval must appear as a resolved card: %v %v", card, auto)
	}
	different := start("go test ./internal/...")
	id = waitForApproval()
	call("POST", "/permissions/"+id+"/answer", object{"option_id": "reject"}, 200)
	if (<-different)["outcome"].(object)["optionId"] != "reject" {
		t.Fatal("different command was approved")
	}
	call("DELETE", "/permission-rules/"+stringValue(rules[0].(map[string]any)["id"]), nil, 204)
	revoked := start("go test ./...")
	id = waitForApproval()
	call("POST", "/permissions/"+id+"/answer", object{"option_id": "reject"}, 200)
	if (<-revoked)["outcome"].(object)["optionId"] != "reject" {
		t.Fatal("revoked command was approved")
	}
}

func TestDeviceCannotManageOrRunLegacyEngines(t *testing.T) {
	fakeScript(t, object{})
	d, call := newAPI(t)
	legacy := object{"id": "eng_legacy", "key": "legacy", "name": "Legacy", "command": d.engines["eng_fake"].Command, "read_only": true}
	if _, err := d.db.Insert("custom_engines", "", legacy); err != nil {
		t.Fatal(err)
	}
	call("POST", "/engines", legacy, 405)
	call("PATCH", "/engines/eng_legacy", object{"name": "Changed"}, 405)
	call("DELETE", "/engines/eng_legacy", nil, 405)
	call("GET", "/engines/eng_legacy", nil, 404)
	call("POST", "/engines/eng_legacy/test", nil, 404)
	items := call("GET", "/engines", nil, 200)["items"].([]any)
	if len(items) != len(d.engines) {
		t.Fatalf("the registry included a database-supplied engine: %v", items)
	}
	call("POST", "/engines/eng_fake/test", nil, 200)
}

func TestQuestionAnswer(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Question fixture"}, 201)
	agent := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	session := call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": agent["id"]}, 201)
	sessionID := stringValue(session["id"])
	fakeScript(t, map[string]any{"Rhea": [][]object{{{"text": "Thanks for the answer."}}}})
	answer, err := d.askUser(t.Context(), mcp.Session{SessionID: sessionID, SpaceID: stringValue(space["id"]), AgentID: stringValue(agent["id"])},
		json.RawMessage(`{"question":"Which release?","options":["December","January"]}`))
	if err != nil {
		t.Fatal(err)
	}
	msg := call("POST", "/sessions/"+sessionID+"/messages", object{"text": "December"}, 202)
	if msg["answered_card"] != answer.(object)["question_id"] {
		t.Fatalf("question answer was not linked: %v", msg)
	}
	items := call("GET", "/questions", nil, 200)["items"].([]any)
	if len(items) != 0 {
		t.Fatalf("answered question still pending: %v", items)
	}
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", "/sessions/"+sessionID+"/messages", nil, 200)), "Thanks for the answer.")
	})

}

func TestGoalSpanSplitDoesNotDoubleCountConcurrentWork(t *testing.T) {
	result := spanSplit([]clientSpan{
		{name: "issue", start: 0, duration: 90},
		{name: "issue", start: 25, duration: 100},
		{name: "check", start: 78, duration: 12},
		{name: "permission_wait", start: 82, duration: 20},
	}, 0, 140)
	want := object{"waiting_on_you_ms": int64(20), "tools_ms": int64(4), "agents_ms": int64(101), "idle_ms": int64(15)}
	if encode(result) != encode(want) {
		t.Fatalf("span split: got %v, want %v", result, want)
	}
}

func TestGoalCostAndTimelineReadRecordedRuns(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Timing fixture"}, 201)
	spaceID := stringValue(space["id"])
	agent := call("POST", "/agents", object{"name": "Kai", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	agentID := stringValue(agent["id"])
	now := time.Now()
	goalID, issueID, runID := newID("gol"), newID("iss"), newID("run")
	if err := d.transaction(func(tx *sql.Tx) error {
		goal := object{"id": goalID, "space_id": spaceID, "state": "done", "started_at": now.Add(-5 * time.Second).UTC().Format(timeLayout), "closed_at": now.UTC().Format(timeLayout)}
		if _, err := tx.Exec("INSERT INTO goals(id,parent,state,data) VALUES(?,?,'done',?)", goalID, spaceID, encode(goal)); err != nil {
			return err
		}
		issue := object{"id": issueID, "goal_id": goalID, "agent_id": agentID, "state": "done", "created_at": timestamp()}
		if _, err := tx.Exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,'done',?)", issueID, goalID, encode(issue)); err != nil {
			return err
		}
		run := object{"id": runID, "issue_id": issueID, "agent_id": agentID, "engine": "eng_fake", "created_at": timestamp(),
			"usage": object{"totalTokens": 31}, "cost": 0.125, "elapsed_ms": 1500, "ttft_ms": 800}
		_, err := tx.Exec("INSERT INTO runs(id,parent,state,data) VALUES(?,?,'ended',?)", runID, issueID, encode(run))
		return err
	}); err != nil {
		t.Fatal(err)
	}
	d.recordSpan("", "", issueID, agentID, "issue", "ok", now.Add(-2500*time.Millisecond))
	eventually(t, func() bool {
		return len(call("GET", "/goals/"+goalID+"/timeline", nil, 200)["spans"].([]any)) == 1
	})
	cost := call("GET", "/goals/"+goalID+"/cost", nil, 200)
	if cost["tokens"] != float64(31) || cost["cost"] != 0.125 || cost["agent_time_ms"] != float64(1500) {
		t.Fatalf("cost lost reported telemetry: %v", cost)
	}
	span := call("GET", "/spans?goal_id="+goalID+"&name=issue", nil, 200)["items"].([]any)
	if len(span) != 1 || span[0].(map[string]any)["trace_id"] != goalID {
		t.Fatalf("span was not associated with its goal: %v", span)
	}
	stats := call("GET", "/agents/"+agentID+"/stats", nil, 200)
	if stats["issues"] != float64(1) || stats["ttft_p50_ms"] != float64(800) {
		t.Fatalf("agent stats lost recorded timings: %v", stats)
	}
}
