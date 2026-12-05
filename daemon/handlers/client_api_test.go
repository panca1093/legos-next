package handlers

import (
	"context"
	"database/sql"

	"encoding/json"
	"strings"
	"testing"
	"time"

	"factory/internal/mcp"
)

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

func TestCustomEngineLifecycleAndQuestionAnswer(t *testing.T) {
	d, call := newAPI(t)
	engine := call("POST", "/engines", object{"key": "fixture-engine", "name": "Fixture", "command": d.engines["eng_fake"].Command,
		"args": d.engines["eng_fake"].Args, "read_only": true, "env": object{"TEST_FLAG": "hidden"}}, 201)
	id := stringValue(engine["id"])
	if engine["env"] != nil || engine["custom"] != true {
		t.Fatalf("unexpected engine response: %v", engine)
	}
	updated := call("PATCH", "/engines/"+id, object{"name": "Renamed fixture"}, 200)
	if updated["name"] != "Renamed fixture" {
		t.Fatalf("engine rename not saved: %v", updated)
	}
	space := call("POST", "/spaces", object{"name": "Question fixture"}, 201)
	agent := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": id, "can_lead": true}, 201)
	call("DELETE", "/engines/"+id, nil, 409)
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
	other := call("POST", "/engines", object{"name": "Unused", "command": "unused"}, 201)
	otherID := stringValue(other["id"])
	call("DELETE", "/engines/"+otherID, nil, 204)
	call("GET", "/engines/"+otherID, nil, 404)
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
