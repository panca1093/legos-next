package handlers

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"factory/internal/acp"
	"factory/internal/store"
	"factory/routes"
)

func chatIdle(d *Server) bool {
	d.mu.Lock()
	defer d.mu.Unlock()
	return len(d.turns) == 0
}

func newChatAgent(t *testing.T, call func(method, path string, input any, want int) object, name string) (string, string) {
	t.Helper()
	agent := call("POST", "/agents", object{"name": name, "role": "Helper", "soul": "I am " + name + " soul", "skills": []string{"go"}, "engine_id": "eng_fake"}, 201)
	return stringValue(agent["id"]), "/agents/" + stringValue(agent["id"]) + "/chat"
}

func TestAgentChatStreamsReplyAndPersists(t *testing.T) {
	fakeScript(t, map[string]any{"Mira": [][]object{{{"text": "Hello from chat."}}}})
	d, call := newAPI(t)
	_, url := newChatAgent(t, call, "Mira")
	chat := call("GET", url, nil, 200)
	if !strings.HasPrefix(stringValue(chat["id"]), "ach_") {
		t.Fatalf("unexpected chat: %v", chat)
	}
	call("POST", url+"/messages", object{"text": "hi"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "Hello from chat.") && chatIdle(d)
	})
	if items := call("GET", url+"/messages", nil, 200)["items"].([]any); len(items) != 2 {
		t.Fatalf("want user and agent messages, got %v", items)
	}
	var events int
	if err := d.db.QueryRow("SELECT count(*) FROM events WHERE topic LIKE 'agent:%' AND type='message.delta'").Scan(&events); err != nil || events == 0 {
		t.Fatalf("no streamed deltas on the agent topic: %d %v", events, err)
	}
}

func TestAgentChatHasNoWorktreeAndDeniesPermissions(t *testing.T) {
	fakeScript(t, map[string]any{"Mira": [][]object{{{"permission": object{"kind": "execute", "title": "rm -rf"}}, {"text": " done"}}}})
	d, call := newAPI(t)
	_, url := newChatAgent(t, call, "Mira")
	chat := call("GET", url, nil, 200)
	call("POST", url+"/messages", object{"text": "do it"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "Permission rejected.") && chatIdle(d)
	})
	var worktrees, permissions int
	if err := d.db.QueryRow("SELECT (SELECT count(*) FROM worktrees),(SELECT count(*) FROM permissions)").Scan(&worktrees, &permissions); err != nil {
		t.Fatal(err)
	}
	if worktrees != 0 || permissions != 0 {
		t.Fatalf("worktrees=%d permission cards=%d, want none", worktrees, permissions)
	}
	if _, err := os.Stat(filepath.Join(d.root, "agent-chats", stringValue(chat["id"]))); err != nil {
		t.Fatalf("chat directory missing: %v", err)
	}
}

func TestAgentGoalProposeLandsInChosenSession(t *testing.T) {
	d, call := newAPI(t)
	mira, url := newChatAgent(t, call, "Mira")
	rhea := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	kai := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake"}, 201)
	open := call("POST", "/spaces", object{"name": "open"}, 201)
	closed := call("POST", "/spaces", object{"name": "closed", "agent_ids": []string{stringValue(rhea["id"]), stringValue(kai["id"])}}, 201)
	session := func(space object) string {
		return stringValue(call("POST", "/spaces/"+stringValue(space["id"])+"/sessions", object{"mode": "none", "lead_agent_id": rhea["id"]}, 201)["id"])
	}
	openSession, closedSession := session(open), session(closed)
	fakeScript(t, map[string]any{"Mira": [][]object{
		{{"mcp": "agent_goal_propose", "args": withTarget(goodPlan("Not a lead"), open, openSession)}},
		{{"mcp": "agent_goal_propose", "args": withTarget(goodPlan("Ship it"), open, openSession)}},
		{{"mcp": "agent_goal_propose", "args": withTarget(goodPlan("Sneak in"), closed, closedSession)}},
	}})
	send := func(text, want string) {
		call("POST", url+"/messages", object{"text": text}, 202)
		eventually(t, func() bool {
			return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), want) && chatIdle(d)
		})
	}
	send("propose as a non-lead", "MCP error: forbidden")
	if goals := call("GET", "/spaces/"+stringValue(open["id"])+"/goals", nil, 200)["items"].([]any); len(goals) != 0 {
		t.Fatalf("non-lead agent proposed a goal: %v", goals)
	}
	if _, err := d.db.Exec("UPDATE agents SET data=json_set(data,'$.can_lead',json('true')) WHERE id=?", mira); err != nil {
		t.Fatal(err)
	}
	send("propose", "MCP ok")
	cards := encode(call("GET", "/sessions/"+openSession+"/messages", nil, 200))
	if !strings.Contains(cards, `"card":"goal_proposal"`) {
		t.Fatalf("no goal card in the chosen session: %s", cards)
	}
	goals := call("GET", "/spaces/"+stringValue(open["id"])+"/goals", nil, 200)["items"].([]any)
	if len(goals) != 1 {
		t.Fatalf("want one goal, got %v", goals)
	}
	goal := goals[0].(map[string]any)
	if goal["session_id"] != openSession || goal["origin"].(map[string]any)["agent_chat_message_id"] == "" {
		t.Fatalf("goal lacks session or back-link: %v", goal)
	}
	var userMessage string
	if err := d.db.QueryRow("SELECT id FROM agent_chat_messages WHERE json_extract(data,'$.author.kind')='user' ORDER BY seq DESC LIMIT 1").Scan(&userMessage); err != nil || goal["origin"].(map[string]any)["agent_chat_message_id"] != userMessage {
		t.Fatalf("back-link %v does not name the chat message %s (%v)", goal["origin"], userMessage, err)
	}
	send("again", "MCP error: forbidden")
	if goals := call("GET", "/spaces/"+stringValue(closed["id"])+"/goals", nil, 200)["items"].([]any); len(goals) != 0 {
		t.Fatalf("goal created in a space the agent is not in: %v", goals)
	}
}

func withTarget(plan object, space object, session string) object {
	plan["space_id"], plan["session_id"] = space["id"], session
	return plan
}

func TestAgentChatSurvivesRestart(t *testing.T) {
	fakeScript(t, map[string]any{"Mira": [][]object{{{"text": "Remembered."}}}})
	d, call := newAPI(t)
	agentID, url := newChatAgent(t, call, "Mira")
	chatID := stringValue(call("GET", url, nil, 200)["id"])
	call("POST", url+"/messages", object{"text": "hi"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "Remembered.") && chatIdle(d)
	})
	db, err := store.Open(filepath.Join(d.root, "legos.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { db.Close() })
	d2 := New(t.Context(), db, d.root, []acp.Engine{d.engines["eng_fake"]})
	t.Cleanup(d2.Close)
	handler, err := routes.New(d2.Register)
	if err != nil {
		t.Fatal(err)
	}
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	code, _, err := d2.NewPairingCode("daemon")
	if err != nil {
		t.Fatal(err)
	}
	get := func(method, path, token string, payload string) []byte {
		req, _ := http.NewRequestWithContext(t.Context(), method, server.URL+"/api/v1"+path, bytes.NewBufferString(payload))
		req.Header.Set("Authorization", "Bearer "+token)
		resp, err := server.Client().Do(req)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		data, _ := io.ReadAll(resp.Body)
		return data
	}
	paired := object{}
	if err := json.Unmarshal(get("POST", "/pair", "", encode(object{"code": code, "device_name": "again", "platform": "cli"})), &paired); err != nil {
		t.Fatal(err)
	}
	token := stringValue(paired["token"])
	history := string(get("GET", "/agents/"+agentID+"/chat/messages", token, ""))
	if !strings.Contains(history, "Remembered.") || !strings.Contains(history, `"text":"hi"`) {
		t.Fatalf("history lost after restart: %s", history)
	}
	if !strings.Contains(string(get("GET", url, token, "")), chatID) {
		t.Fatal("chat identity changed after restart")
	}
}

func TestAgentChatSlashCommands(t *testing.T) {
	d, call := newAPI(t)
	d.engines["eng_other"] = acp.Engine{Key: "other", Name: "Other", Command: d.engines["eng_fake"].Command, Args: d.engines["eng_fake"].Args}
	agentID, url := newChatAgent(t, call, "Mira")
	say := func(text, want string) {
		t.Helper()
		call("POST", url+"/messages", object{"text": text}, 202)
		if got := encode(call("GET", url+"/messages", nil, 200)); !strings.Contains(got, want) {
			t.Fatalf("%s: want %q in %s", text, want, got)
		}
	}
	say("/soul", "I am Mira soul")
	say("/skills", `"text":"go"`)
	say("/memory", "No memory notes for this agent.")
	say("/engine", "eng_fake (installed: true)")
	say("/engine eng_other", "Engine set to eng_other")
	if got := call("GET", "/agents/"+agentID, nil, 200)["engine_id"]; got != "eng_other" {
		t.Fatalf("engine not swapped: %v", got)
	}
	say("/engine eng_missing", "Unknown engine eng_missing.")
	if got := call("GET", "/agents/"+agentID, nil, 200)["engine_id"]; got != "eng_other" {
		t.Fatalf("unknown engine changed the agent: %v", got)
	}
}

func TestAgentChatRefusesEngineWithoutReadOnlyMode(t *testing.T) {
	d, call := newAPI(t)
	d.engines["eng_plain"] = acp.Engine{Key: "plain", Name: "Plain", Command: "plain-acp"}
	agent := call("POST", "/agents", object{"name": "Pia", "role": "Helper", "engine_id": "eng_plain"}, 201)
	url := "/agents/" + stringValue(agent["id"]) + "/chat"
	call("GET", url, nil, 200)
	got := call("POST", url+"/messages", object{"text": "edit README.md"}, 422)
	if got["code"] != "engine_unsupported" {
		t.Fatalf("response = %v", got)
	}
}
