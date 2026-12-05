package handlers

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func messageCount(call func(method, path string, input any, want int) object, agentID string) int {
	return len(call("GET", "/agents/"+agentID+"/chat/messages", nil, 200)["items"].([]any))
}

func TestFailedEngineTestLeavesAgentNotReady(t *testing.T) {
	fakeScript(t, map[string]any{"Mira": [][]object{{{"text": "Hello."}}}})
	t.Setenv("LEGOS_FAKE_FAIL_NEW", "no credentials")
	d, call := newAPI(t)
	agent := call("POST", "/agents", object{"name": "Mira", "role": "Helper", "engine_id": "eng_fake"}, 201)
	id := stringValue(agent["id"])
	if agent["ready"] != false {
		t.Fatalf("new agent must not be ready: %v", agent)
	}
	failure := call("POST", "/engines/eng_fake/test", object{"agent_id": id}, 502)
	if failure["retryable"] != true || !strings.Contains(stringValue(failure["detail"]), "no credentials") {
		t.Fatalf("want the engine's own message and a retryable shape: %v", failure)
	}
	if call("GET", "/agents/"+id, nil, 200)["ready"] != false || messageCount(call, id) != 0 || !chatIdle(d) {
		t.Fatal("failed test must leave the agent not ready with no welcome")
	}
}

func TestEngineTestSendsNoPromptAndWelcomeIsIdempotent(t *testing.T) {
	fakeScript(t, map[string]any{"Mira": [][]object{{{"text": "Hello, welcome."}}}})
	log := filepath.Join(t.TempDir(), "methods.log")
	t.Setenv("LEGOS_FAKE_LOG", log)
	d, call := newAPI(t)
	agent := call("POST", "/agents", object{"name": "Mira", "role": "Helper", "engine_id": "eng_fake"}, 201)
	id := stringValue(agent["id"])

	call("POST", "/engines/eng_fake/test", nil, 200)
	data, _ := os.ReadFile(log)
	if methods := strings.Fields(string(data)); strings.Join(methods, ",") != "initialize,session/new" {
		t.Fatalf("engine test must not prompt, fake saw %v", methods)
	}
	if call("GET", "/agents/"+id, nil, 200)["ready"] != true || messageCount(call, id) != 0 {
		t.Fatal("a passing test without agent_id makes the agent ready and sends nothing")
	}

	call("POST", "/engines/eng_fake/test", object{"agent_id": id}, 200)
	eventually(t, func() bool { return messageCount(call, id) == 1 && chatIdle(d) })
	if !strings.Contains(encode(call("GET", "/agents/"+id+"/chat/messages", nil, 200)), "Hello, welcome.") {
		t.Fatal("welcome not persisted")
	}
	var deltas int
	if err := d.db.QueryRow("SELECT count(*) FROM events WHERE topic=? AND type='message.delta'", "agent:"+id).Scan(&deltas); err != nil || deltas == 0 {
		t.Fatalf("welcome did not stream on agent:%s (%d, %v)", id, deltas, err)
	}
	if started := call("POST", "/engines/eng_fake/test", object{"agent_id": id}, 200)["welcome_started"]; started != false {
		t.Fatalf("second trigger started a welcome: %v", started)
	}
	if messageCount(call, id) != 1 {
		t.Fatal("second trigger added a message")
	}

	if _, err := d.db.Exec("UPDATE engine_tests SET passed=0"); err != nil {
		t.Fatal(err)
	}
	if call("GET", "/agents/"+id, nil, 200)["ready"] != false {
		t.Fatal("readiness must follow the engine's recorded test")
	}
}

func TestOnboardingHeadless(t *testing.T) {
	fakeScript(t, map[string]any{"Mira": [][]object{{{"text": "Hi! Space Home has one source."}, {"text": " What shall we do?"}}}})
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Home"}, 201)
	spaceID := stringValue(space["id"])
	call("POST", "/spaces/"+spaceID+"/sources", object{"kind": "link", "name": "Docs", "url": "https://example.com/docs"}, 201)
	prompt, err := d.welcomePrompt(spaceID)
	if err != nil || !strings.Contains(prompt, "Home") || !strings.Contains(prompt, "Docs (link)") {
		t.Fatalf("welcome prompt must name the space and its sources: %q %v", prompt, err)
	}
	agent := call("POST", "/agents", object{"name": "Mira", "role": "Helper", "engine_id": "eng_fake"}, 201)
	id := stringValue(agent["id"])
	call("POST", "/engines/eng_fake/test", object{"agent_id": id, "space_id": spaceID}, 200)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", "/agents/"+id+"/chat/messages", nil, 200)), "What shall we do?") && chatIdle(d)
	})
	if call("GET", "/agents/"+id, nil, 200)["ready"] != true {
		t.Fatal("agent should be ready")
	}
	var completed int
	if err := d.db.QueryRow("SELECT count(*) FROM events WHERE topic=? AND type='message.completed'", "agent:"+id).Scan(&completed); err != nil || completed != 1 {
		t.Fatalf("want one completed welcome on agent:%s, got %d %v", id, completed, err)
	}
}
