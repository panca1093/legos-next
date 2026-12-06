package handlers

import (
	"context"
	"encoding/json"
	"errors"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"factory/internal/goal"
	"factory/internal/mcp"
)

type recordingExec struct {
	goal.Nop
	mu      sync.Mutex
	started []string
	stopped []string
}

func (e *recordingExec) Start(_ context.Context, id string) error {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.started = append(e.started, id)
	return nil
}

func (e *recordingExec) Cancel(_ context.Context, id string) error {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.stopped = append(e.stopped, id)
	return nil
}

func (e *recordingExec) count(list *[]string) int {
	e.mu.Lock()
	defer e.mu.Unlock()
	return len(*list)
}

func goodPlan(title string) object {
	return object{"title": title, "checks": []object{{"kind": "command", "spec": object{"run": "go test ./..."}}},
		"issues": []object{
			{"key": "impl", "agent": "Kai", "kind": "edit", "title": "Implement", "brief": "do it"},
			{"key": "rev", "agent": "Rhea", "kind": "review", "title": "Review", "blocked_by": []string{"impl"}},
		}}
}

func TestLeadProposesGoalAndTextStartsIt(t *testing.T) {
	bad := goodPlan("bad")
	bad["issues"].([]object)[0]["agent"] = "Zed"
	fakeScript(t, map[string]any{"Rhea": [][]object{
		{{"mcp": "goal_propose", "args": bad}},
		{{"mcp": "goal_propose", "args": goodPlan("Ship healthz")}},
	}})
	d, call := newAPI(t)
	exec := &recordingExec{}
	d.exec = exec
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	rhea := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake"}, 201)
	spaceURL := "/spaces/" + stringValue(space["id"])
	session := call("POST", spaceURL+"/sessions", object{"mode": "none", "lead_agent_id": rhea["id"]}, 201)
	url := "/sessions/" + stringValue(session["id"])
	idle := func() bool {
		d.mu.Lock()
		defer d.mu.Unlock()
		return len(d.turns) == 0
	}

	call("POST", url+"/messages", object{"text": "plan it"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "MCP error: plan_invalid") && idle()
	})
	if goals := call("GET", spaceURL+"/goals", nil, 200)["items"].([]any); len(goals) != 0 {
		t.Fatalf("invalid plan created a goal: %v", goals)
	}

	call("POST", url+"/messages", object{"text": "plan again"}, 202)
	eventually(t, func() bool {
		return strings.Contains(encode(call("GET", url+"/messages", nil, 200)), "MCP ok") && idle()
	})
	goals := call("GET", spaceURL+"/goals", nil, 200)["items"].([]any)
	if len(goals) != 1 {
		t.Fatalf("want 1 goal, got %v", goals)
	}
	g := goals[0].(map[string]any)
	if g["state"] != "proposed" || g["proposed_by"] != rhea["id"] || len(g["issues"].([]any)) != 2 || len(g["checks"].([]any)) != 1 || g["limits"].(map[string]any)["minutes"] != float64(30) {
		t.Fatalf("unexpected goal: %v", g)
	}
	if !strings.Contains(encode(call("GET", url+"/messages", nil, 200)), `"card":"goal_proposal","ref":"`+stringValue(g["id"])) {
		t.Fatal("no goal_proposal card message")
	}

	answer := call("POST", url+"/messages", object{"text": "go"}, 202)
	if answer["answered_card"] != g["id"] {
		t.Fatalf("answered_card = %v, want %v", answer["answered_card"], g["id"])
	}
	if got := call("GET", "/goals/"+stringValue(g["id"]), nil, 200); got["state"] != "active" || got["started_at"] == nil {
		t.Fatalf("goal not active: %v", got)
	}
	eventually(t, func() bool { return exec.count(&exec.started) == 1 })
}

func TestGoalProposeRequiresLead(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	_, err := d.proposeGoal(t.Context(), mcp.Session{SpaceID: stringValue(space["id"])}, json.RawMessage(`{}`))
	var te *mcp.ToolError
	if !asToolError(err, &te) || te.Code != "forbidden" {
		t.Fatalf("want forbidden, got %v", err)
	}
}

func asToolError(err error, target **mcp.ToolError) bool {
	te, ok := err.(*mcp.ToolError)
	*target = te
	return ok
}

func TestGoalRESTLifecycle(t *testing.T) {
	d, call := newAPI(t)
	exec := &recordingExec{}
	d.exec = exec
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	spaceID := stringValue(space["id"])
	rhea := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	kai := call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake"}, 201)
	session := call("POST", "/spaces/"+spaceID+"/sessions", object{"mode": "none", "lead_agent_id": rhea["id"]}, 201)
	propose := func(title string) string {
		raw, _ := json.Marshal(goodPlan(title))
		out, err := d.proposeGoal(t.Context(), mcp.Session{SessionID: stringValue(session["id"]), SpaceID: spaceID, AgentID: stringValue(rhea["id"]), CanLead: true}, raw)
		if err != nil {
			t.Fatal(err)
		}
		return out.(object)["goal_id"].(string)
	}

	started := propose("a")
	call("POST", "/goals/"+started+"/start", nil, 202)
	call("POST", "/goals/"+started+"/start", nil, 409)
	call("POST", "/goals/"+started+"/decline", nil, 409)
	if exec.count(&exec.started) != 1 {
		t.Fatal("executor not started exactly once")
	}
	call("POST", "/goals/"+started+"/cancel", nil, 202)
	if got := call("GET", "/goals/"+started, nil, 200); got["state"] != "cancelled" || got["closed_at"] == nil {
		t.Fatalf("not cancelled: %v", got)
	}
	call("POST", "/goals/"+started+"/cancel", nil, 409)
	if exec.count(&exec.stopped) != 1 {
		t.Fatal("executor not cancelled")
	}

	declined := propose("b")
	if got := call("POST", "/goals/"+declined+"/decline", nil, 200); got["state"] != "declined" || got["closed_at"] == nil {
		t.Fatalf("not declined: %v", got)
	}
	call("POST", "/goals/nope/start", nil, 404)

	edited := propose("c")
	patch := func(tag string, input object) (int, object) {
		view, err := d.goalView(edited)
		if err != nil {
			t.Fatal(err)
		}
		req := httptest.NewRequest("PATCH", "/goals/"+edited, strings.NewReader(encode(input)))
		req.SetPathValue("goal_id", edited)
		req.Header.Set("If-Match", map[string]string{"fresh": etag(view), "stale": `"stale"`}[tag])
		rec := httptest.NewRecorder()
		if err := d.patchGoal(rec, req, ""); err != nil {
			var p problem
			if !errors.As(err, &p) {
				t.Fatal(err)
			}
			return p.status, nil
		}
		var out object
		_ = json.Unmarshal(rec.Body.Bytes(), &out)
		return rec.Code, out
	}
	if status, _ := patch("stale", goodPlan("c2")); status != 412 {
		t.Fatalf("stale ETag: got %d", status)
	}
	replacement := goodPlan("c2")
	replacement["issues"] = []object{{"key": "only", "agent_id": kai["id"], "title": "Only", "brief": "x"}}
	replacement["limits"] = object{"minutes": 5, "tokens": 1000}
	status, out := patch("fresh", replacement)
	if status != 200 || out["title"] != "c2" || len(out["issues"].([]any)) != 1 || out["limits"].(map[string]any)["minutes"] != float64(5) {
		t.Fatalf("patch failed: %d %v", status, out)
	}
	replacement["issues"] = []object{{"key": "only", "agent_id": "agt_nope", "title": "Only"}}
	if status, _ := patch("fresh", replacement); status != 422 {
		t.Fatalf("unknown agent: got %d", status)
	}
}

func TestGoalStartBlocksWhenTheCandidateCannotBeCreated(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	spaceID := stringValue(space["id"])
	rhea := call("POST", "/agents", object{"name": "Rhea", "role": "Lead", "engine_id": "eng_fake", "can_lead": true}, 201)
	call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake"}, 201)
	session := call("POST", "/spaces/"+spaceID+"/sessions", object{"mode": "none", "lead_agent_id": rhea["id"]}, 201)
	raw, _ := json.Marshal(goodPlan("no repo"))
	out, err := d.proposeGoal(t.Context(), mcp.Session{SessionID: stringValue(session["id"]), SpaceID: spaceID, AgentID: stringValue(rhea["id"]), CanLead: true}, raw)
	if err != nil {
		t.Fatal(err)
	}
	id := out.(object)["goal_id"].(string)
	call("POST", "/goals/"+id+"/start", nil, 400)
	if got := call("GET", "/goals/"+id, nil, 200); got["state"] != "blocked" || !strings.Contains(stringValue(got["reason"]), "repo") {
		t.Fatalf("want blocked with a repo reason, got %v %v", got["state"], got["reason"])
	}
}
