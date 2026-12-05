package handlers

import (
	"bytes"
	"context"
	"database/sql"
	"errors"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"factory/internal/goal"
	"factory/internal/mcp"
	"factory/internal/memory"
)

type downEmbedder struct{}

func (downEmbedder) Embed(context.Context, string) ([]float32, error) { return nil, errors.New("down") }

type memoryFixture struct {
	d                 *Server
	call              func(method, path string, input any, want int) object
	spaceA, spaceB, a string
}

func newMemoryFixture(t *testing.T) *memoryFixture {
	t.Helper()
	d, call := newAPI(t)
	d.memory.embed = memory.Fake{}
	return &memoryFixture{d: d, call: call,
		spaceA: stringValue(call("POST", "/spaces", object{"name": "a"}, 201)["id"]),
		spaceB: stringValue(call("POST", "/spaces", object{"name": "b"}, 201)["id"]),
		a:      stringValue(call("POST", "/agents", object{"name": "Mira", "role": "Helper", "engine_id": "eng_fake"}, 201)["id"])}
}

func (f *memoryFixture) note(scope, id, title, text string, pinned bool) object {
	return f.call("POST", "/memory", object{"scope": scope, "scope_id": id, "title": title, "body": text, "pinned": pinned}, 201)
}

func joined(notes []string) string { return strings.Join(notes, "\n") }

func TestMemoryRetrievalRules(t *testing.T) {
	f := newMemoryFixture(t)
	f.note("space", f.spaceA, "Style", "always run gofmt before commit", true)
	f.note("space", f.spaceA, "Staging", "the staging database is named quokka", false)
	f.note("space", f.spaceB, "Other", "the staging database is named wombat", false)
	f.note("user", "", "Tone", "prefer short replies about staging database", false)
	f.note("agent", f.a, "Skill", "staging database migrations use goose", false)

	got := joined(f.d.retrieveNotes(f.spaceA, f.a, "which staging database"))
	for _, want := range []string{"gofmt", "quokka", "short replies", "goose"} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %q in %q", want, got)
		}
	}
	if strings.Contains(got, "wombat") {
		t.Errorf("space B note leaked into space A: %q", got)
	}
	if unrelated := joined(f.d.retrieveNotes(f.spaceA, f.a, "zzz qqq")); !strings.Contains(unrelated, "gofmt") {
		t.Errorf("pinned note must always be included: %q", unrelated)
	}

	var uses float64
	if err := f.d.db.QueryRow("SELECT json_extract(data,'$.uses') FROM memory_notes WHERE json_extract(data,'$.title')='Staging'").Scan(&uses); err != nil || uses < 1 {
		t.Errorf("uses = %v, %v", uses, err)
	}

	for i := range 12 {
		f.note("space", f.spaceA, "bulk", strings.Repeat("filler ", i+1)+"staging", false)
	}
	if n := len(f.d.retrieveNotes(f.spaceA, f.a, "filler staging")); n > 1+memory.TopK {
		t.Errorf("returned %d notes, want at most pinned + %d", n, memory.TopK)
	}
}

func TestMemoryOffAndPendingNeverReturned(t *testing.T) {
	f := newMemoryFixture(t)
	off := stringValue(f.call("POST", "/agents", object{"name": "Quiet", "role": "Helper", "engine_id": "eng_fake", "memory_on": false}, 201)["id"])
	f.note("space", f.spaceA, "Fact", "the staging database is named quokka", true)
	if got := f.d.retrieveNotes(f.spaceA, off, "staging database"); got != nil {
		t.Errorf("memory off returned %v", got)
	}
	if _, err := f.d.saveNote(noteInput{scopeKey: "space:" + f.spaceA, title: "Draft", body: "pending staging database secret", actor: "agent:" + f.a, goalID: "gol_x"}); err != nil {
		t.Fatal(err)
	}
	if got := joined(f.d.retrieveNotes(f.spaceA, f.a, "pending staging database secret")); strings.Contains(got, "secret") {
		t.Errorf("pending note returned: %q", got)
	}
	_, err := f.d.memorySave(t.Context(), mcp.Session{SpaceID: f.spaceA, AgentID: off}, []byte(`{"title":"x","body":"y"}`))
	var te *mcp.ToolError
	if !errors.As(err, &te) || te.Code != "forbidden" {
		t.Errorf("save with memory off: %v", err)
	}
}

func TestMemoryGoalDoneSavesAndCancelDeletes(t *testing.T) {
	f := newMemoryFixture(t)
	insert := func(table, id, parent, state string, v object) {
		if _, err := f.d.db.Exec("INSERT INTO "+table+"(id,parent,state,data) VALUES(?,?,?,?)", id, parent, state, encode(v)); err != nil {
			t.Fatal(err)
		}
	}
	saveInGoal := func(goalID, title string) string {
		issueID := newID("iss")
		insert("issues", issueID, goalID, "running", object{"id": issueID, "goal_id": goalID, "space_id": f.spaceA})
		out, err := f.d.memorySave(t.Context(), mcp.Session{SpaceID: f.spaceA, AgentID: f.a, IssueID: issueID}, []byte(`{"title":"`+title+`","body":"deploys go through the blue pipeline"}`))
		if err != nil || out.(object)["state"] != "pending" {
			t.Fatalf("save: %v %v", out, err)
		}
		return stringValue(out.(object)["id"])
	}
	count := func(kind string) (n int) {
		_ = f.d.db.QueryRow("SELECT count(*) FROM events WHERE type=? AND topic=?", kind, "space:"+f.spaceA).Scan(&n)
		return
	}
	state := func(id string) (s string) {
		_ = f.d.db.QueryRow("SELECT state FROM memory_notes WHERE id=?", id).Scan(&s)
		return
	}

	met := newID("gol")
	insert("goals", met, f.spaceA, "checking", object{"id": met, "space_id": f.spaceA, "session_id": "ses_x", "state": "checking"})
	kept := saveInGoal(met, "Pipeline")
	if count("memory.saved") != 0 {
		t.Fatal("pending save must not emit memory.saved")
	}
	if _, err := f.d.moveGoal(met, goal.Checking, goal.Met, nil); err != nil {
		t.Fatal(err)
	}
	if state(kept) != "pending" || count("memory.saved") != 0 {
		t.Fatalf("a met goal can still be reopened: state=%s saved events=%d", state(kept), count("memory.saved"))
	}
	if _, err := f.d.moveGoal(met, goal.Met, goal.Done, nil); err != nil {
		t.Fatal(err)
	}
	if state(kept) != "saved" || count("memory.saved") != 1 {
		t.Fatalf("after done: state=%s saved events=%d", state(kept), count("memory.saved"))
	}
	if !strings.Contains(joined(f.d.retrieveNotes(f.spaceA, f.a, "blue pipeline")), "blue pipeline") {
		t.Fatal("promoted note not retrievable")
	}

	cancelled := newID("gol")
	insert("goals", cancelled, f.spaceA, "active", object{"id": cancelled, "space_id": f.spaceA, "session_id": "ses_x", "state": "active"})
	dropped := saveInGoal(cancelled, "Scratch")
	if _, err := f.d.moveGoal(cancelled, goal.Active, goal.Cancelled, nil); err != nil {
		t.Fatal(err)
	}
	var vectors int
	_ = f.d.db.QueryRow("SELECT count(*) FROM memory_vec WHERE note_id NOT IN (SELECT rowid FROM memory_notes)").Scan(&vectors)
	if state(dropped) != "" || count("memory.deleted") != 1 || vectors != 0 {
		t.Fatalf("after cancel: state=%q deleted events=%d orphan vectors=%d", state(dropped), count("memory.deleted"), vectors)
	}
}

func TestMemoryRESTCRUDWithETag(t *testing.T) {
	f := newMemoryFixture(t)
	note := f.note("space", f.spaceA, "Fact", "one", false)
	id := stringValue(note["id"])
	if !strings.HasPrefix(id, "mem_") || note["state"] != "saved" || note["saved_by"] != "you" {
		t.Fatalf("created note: %v", note)
	}
	f.call("POST", "/memory", object{"scope": "space", "scope_id": "spc_missing", "title": "x"}, 404)
	f.call("POST", "/memory", object{"scope": "galaxy", "title": "x"}, 400)

	if items := f.call("GET", "/memory?scope=space&scope_id="+f.spaceA+"&q=one", nil, 200)["items"].([]any); len(items) != 1 {
		t.Fatalf("list: %v", items)
	}
	if items := f.call("GET", "/memory?scope=space&scope_id="+f.spaceB, nil, 200)["items"].([]any); len(items) != 0 {
		t.Fatalf("scope filter: %v", items)
	}

	patch := func(tag string) (*httptest.ResponseRecorder, error) {
		req := httptest.NewRequest("PATCH", "/memory/"+id, strings.NewReader(`{"pinned":true,"body":"two"}`))
		req.SetPathValue("note_id", id)
		req.Header.Set("If-Match", tag)
		w := httptest.NewRecorder()
		return w, f.d.patchMemory(w, req, "")
	}
	var p problem
	if _, err := patch(`"stale"`); !errors.As(err, &p) || p.status != 412 {
		t.Fatalf("stale If-Match: %v", err)
	}
	_, stored, _ := f.d.readNote(id)
	w, err := patch(etag(stored))
	if err != nil || w.Code != 200 || w.Header().Get("ETag") == "" || !strings.Contains(w.Body.String(), `"body":"two"`) {
		t.Fatalf("patch: %d %v %s", w.Code, err, w.Body)
	}
	f.call("DELETE", "/memory/"+id, nil, 204)
	f.call("GET", "/memory/"+id, nil, 404)
	var deleted, pinned int
	_ = f.d.db.QueryRow("SELECT count(*) FROM events WHERE type='memory.deleted' AND topic=?", "space:"+f.spaceA).Scan(&deleted)
	_ = f.d.db.QueryRow("SELECT count(*) FROM events WHERE type='memory.saved' AND topic=?", "space:"+f.spaceA).Scan(&pinned)
	if deleted != 1 || pinned != 2 {
		t.Fatalf("events: deleted=%d saved=%d", deleted, pinned)
	}
	f.note("user", "", "Prefs", "short", false)
	var node int
	_ = f.d.db.QueryRow("SELECT count(*) FROM events WHERE type='memory.saved' AND topic='node'").Scan(&node)
	if node != 1 {
		t.Fatalf("user-scope event on node topic: %d", node)
	}
}

func TestMemoryEmbedderDownFallsBackToPinned(t *testing.T) {
	f := newMemoryFixture(t)
	f.d.memory.embed = downEmbedder{}
	pinned := f.note("space", f.spaceA, "Rule", "always gofmt", true)
	plain := f.note("space", f.spaceA, "Fact", "staging is quokka", false)
	if plain["state"] != "saved" {
		t.Fatalf("note not saved: %v", plain)
	}
	var vectors int
	_ = f.d.db.QueryRow("SELECT count(*) FROM memory_vec").Scan(&vectors)
	if vectors != 0 {
		t.Fatalf("vectors stored without an embedder: %d", vectors)
	}
	got := f.d.retrieveNotes(f.spaceA, f.a, "staging quokka")
	if len(got) != 1 || !strings.Contains(got[0], "gofmt") {
		t.Fatalf("fallback notes = %v (pinned %v)", got, pinned["id"])
	}
	f.call("DELETE", "/memory/"+stringValue(plain["id"]), nil, 204)
}

func TestMemoryReindexAfterEmbedderLoads(t *testing.T) {
	f := newMemoryFixture(t)
	f.d.memory.embed = downEmbedder{}
	f.note("space", f.spaceA, "Fact", "staging is quokka", false)
	f.d.memory.embed = memory.Fake{}
	f.d.reindexMemory()
	var vectors int
	_ = f.d.db.QueryRow("SELECT count(*) FROM memory_vec").Scan(&vectors)
	if vectors != 1 {
		t.Fatalf("vectors after reindex: %d", vectors)
	}
	if got := f.d.retrieveNotes(f.spaceA, f.a, "quokka staging"); len(got) != 1 {
		t.Fatalf("retrieval after reindex: %v", got)
	}
}

func TestMemoryNoteReachesNextPrompt(t *testing.T) {
	log := filepath.Join(t.TempDir(), "prompts.log")
	t.Setenv("LEGOS_FAKE_PROMPT_LOG", log)
	fakeScript(t, map[string]any{"Mira": [][]object{{{"text": "ok"}}}})
	f := newMemoryFixture(t)
	f.note("space", f.spaceA, "Staging", "the staging database is named quokka", false)
	session := f.call("POST", "/spaces/"+f.spaceA+"/sessions", object{"mode": "none", "lead_agent_id": f.a}, 201)
	url := "/sessions/" + stringValue(session["id"])
	f.call("POST", url+"/messages", object{"text": "what is the staging database called"}, 202)
	eventually(t, func() bool {
		data, _ := os.ReadFile(log)
		return bytes.Contains(data, []byte("Memory:")) && bytes.Contains(data, []byte("quokka"))
	})
}

func TestAgentChatMemoryCommandListsNotes(t *testing.T) {
	f := newMemoryFixture(t)
	f.note("agent", f.a, "Skill", "goose for migrations", false)
	f.d.mu.Lock()
	defer f.d.mu.Unlock()
	answer, _, err := f.d.agentCommand("ach_x", object{"id": f.a}, "/memory")
	if err != nil || !strings.Contains(answer, "goose for migrations") {
		t.Fatalf("/memory = %q, %v", answer, err)
	}
}

func TestMemoryDeleteDuringReindexDoesNotBreakNextSave(t *testing.T) {
	f := newMemoryFixture(t)
	f.d.memory.embed = downEmbedder{}
	gone := f.note("space", f.spaceA, "Gone", "deleted while reindexing", false)
	f.d.memory.embed = memory.Fake{}
	var rowid int64
	_ = f.d.db.QueryRow("SELECT rowid FROM memory_notes WHERE id=?", gone["id"]).Scan(&rowid)
	f.call("DELETE", "/memory/"+stringValue(gone["id"]), nil, 204)
	if err := f.d.indexNote(stringValue(gone["id"])); err != nil {
		t.Fatal(err)
	}
	stale, _ := memory.Fake{}.Embed(t.Context(), "stale")
	if err := f.d.transaction(func(tx *sql.Tx) error { return memory.Index(tx, rowid, "user", stale) }); err != nil {
		t.Fatal(err)
	}
	f.note("space", f.spaceA, "Next", "saved after the stale vector", false)
	var vectors int
	_ = f.d.db.QueryRow("SELECT count(*) FROM memory_vec").Scan(&vectors)
	if vectors != 1 {
		t.Fatalf("vectors = %d", vectors)
	}
}

type flakyEmbedder struct{ failed bool }

func (e *flakyEmbedder) Embed(ctx context.Context, text string) ([]float32, error) {
	if !e.failed {
		e.failed = true
		return nil, errors.New("not ready")
	}
	return memory.Fake{}.Embed(ctx, text)
}

func TestMemorySaveRetriesIndexAfterEmbedderBecomesReady(t *testing.T) {
	f := newMemoryFixture(t)
	f.d.memory.embed = &flakyEmbedder{}
	f.note("space", f.spaceA, "Fact", "staging is quokka", false)
	var vectors int
	_ = f.d.db.QueryRow("SELECT count(*) FROM memory_vec").Scan(&vectors)
	if vectors != 0 {
		t.Fatalf("vectors = %d", vectors)
	}
	f.d.reindexMemory()
	if got := f.d.retrieveNotes(f.spaceA, f.a, "quokka staging"); len(got) != 1 {
		t.Fatalf("retrieval: %v", got)
	}
}

func TestMemoryPendingNotesDoNotStarveSavedHits(t *testing.T) {
	f := newMemoryFixture(t)
	f.note("space", f.spaceA, "Saved", "the staging database is named quokka", false)
	for i := range memory.TopK + 2 {
		if _, err := f.d.saveNote(noteInput{scopeKey: "space:" + f.spaceA, title: "P", body: "staging database named quokka pending" + strings.Repeat(" x", i), actor: "agent:" + f.a, goalID: "gol_x"}); err != nil {
			t.Fatal(err)
		}
	}
	var vectors int
	_ = f.d.db.QueryRow("SELECT count(*) FROM memory_vec").Scan(&vectors)
	if vectors != 1 {
		t.Fatalf("pending notes indexed: %d vectors", vectors)
	}
	if got := joined(f.d.retrieveNotes(f.spaceA, f.a, "staging database named quokka pending")); !strings.Contains(got, "Saved:") {
		t.Fatalf("saved hit starved: %q", got)
	}
}

func TestMemorySaveOnClosedGoals(t *testing.T) {
	f := newMemoryFixture(t)
	save := func(goalState string) (any, error) {
		goalID, issueID := newID("gol"), newID("iss")
		if _, err := f.d.db.Exec("INSERT INTO goals(id,parent,state,data) VALUES(?,?,?,?)", goalID, f.spaceA, goalState, encode(object{"id": goalID, "space_id": f.spaceA, "state": goalState})); err != nil {
			t.Fatal(err)
		}
		if _, err := f.d.db.Exec("INSERT INTO issues(id,parent,state,data) VALUES(?,?,?,?)", issueID, goalID, "running", encode(object{"id": issueID, "goal_id": goalID, "space_id": f.spaceA})); err != nil {
			t.Fatal(err)
		}
		return f.d.memorySave(t.Context(), mcp.Session{SpaceID: f.spaceA, AgentID: f.a, IssueID: issueID}, []byte(`{"title":"T","body":"closed goal fact"}`))
	}
	out, err := save("met")
	if err != nil || out.(object)["state"] != "pending" {
		t.Fatalf("met goal save: %v %v", out, err)
	}
	out, err = save("done")
	if err != nil || out.(object)["state"] != "saved" {
		t.Fatalf("done goal save: %v %v", out, err)
	}
	var te *mcp.ToolError
	if _, err := save("cancelled"); !errors.As(err, &te) || te.Code != "goal_closed" {
		t.Fatalf("cancelled goal save: %v", err)
	}
}
