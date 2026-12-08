package handlers

import (
	"testing"
	"time"
)

func (f *issueFixture) setBudget(table, id string, budget object) {
	f.t.Helper()
	if _, err := f.d.db.Exec("UPDATE "+table+" SET data=json_set(data,'$.budget',json(?)) WHERE id=?", encode(budget), id); err != nil {
		f.t.Fatal(err)
	}
}

func (f *issueFixture) spend(spaceID, agentID string, tokens int, cost any) {
	f.t.Helper()
	run := object{"id": newID("run"), "space_id": spaceID, "agent_id": agentID, "usage": object{"totalTokens": tokens}, "cost": cost, "created_at": timestamp()}
	if _, err := f.d.db.Exec("INSERT INTO turn_runs(id,data) VALUES(?,?)", run["id"], encode(run)); err != nil {
		f.t.Fatal(err)
	}
}

func (f *issueFixture) budgetCards() (n int) {
	f.t.Helper()
	if err := f.d.db.QueryRow(`SELECT count(*) FROM messages WHERE session_id=? AND data LIKE '%"card":"budget"%'`, f.session).Scan(&n); err != nil {
		f.t.Fatal(err)
	}
	return n
}

func budgetFixture(t *testing.T) *issueFixture {
	done := report(object{"status": "done"})
	return newIssueFixture(t, map[string]any{"Kai": [][]object{done, done, done, done}, "Iris": [][]object{done}}, "Kai", "Iris")
}

func TestSpaceBudgetBlocksIssuesWithOneCard(t *testing.T) {
	f := budgetFixture(t)
	f.setBudget("spaces", f.space, object{"daily_tokens": 100})
	f.spend(f.space, f.agents["Kai"], 100, nil)
	id := f.goal("active")
	issues := []string{f.issue(id, "a", "Kai", "read"), f.issue(id, "b", "Kai", "read"), f.issue(id, "c", "Iris", "read")}
	f.start(id)
	eventually(t, func() bool { return f.state("goals", id) == "blocked" })
	for _, issueID := range issues {
		if f.state("issues", issueID) != "blocked" || f.data("issues", issueID)["reason"] != "daily token budget reached for the space" {
			t.Fatalf("issue = %v", f.data("issues", issueID))
		}
	}
	if n := f.budgetCards(); n != 1 {
		t.Fatalf("cards = %d", n)
	}
	f.call("POST", "/issues/"+issues[0]+"/retry", object{}, 200)
	eventually(t, func() bool { return f.state("issues", issues[0]) == "blocked" })
	if n := f.budgetCards(); n != 1 {
		t.Fatalf("cards after retry = %d", n)
	}
}

func TestAgentBudgetIsIndependentOfSpace(t *testing.T) {
	f := budgetFixture(t)
	f.setBudget("agents", f.agents["Kai"], object{"daily_tokens": 50})
	f.spend(f.space, f.agents["Kai"], 60, nil)
	id := f.goal("active")
	capped, free := f.issue(id, "a", "Kai", "read"), f.issue(id, "b", "Iris", "read")
	f.start(id)
	eventually(t, func() bool { return f.state("issues", capped) == "blocked" && f.state("issues", free) == "done" })
	if r := f.data("issues", capped)["reason"]; r != "daily token budget reached for the agent" {
		t.Fatalf("reason = %v", r)
	}
}

func TestCostBudgetAndTokensOnlyEngines(t *testing.T) {
	f := budgetFixture(t)
	f.setBudget("spaces", f.space, object{"daily_cost": 1.5})
	f.spend(f.space, f.agents["Kai"], 1_000_000, nil)
	id := f.goal("active")
	ok := f.issue(id, "a", "Kai", "read")
	f.start(id)
	eventually(t, func() bool { return f.state("issues", ok) == "done" })
	f.spend(f.space, f.agents["Kai"], 1, 1.5)
	next := f.goal("active")
	blocked := f.issue(next, "b", "Kai", "read")
	f.start(next)
	eventually(t, func() bool { return f.state("issues", blocked) == "blocked" })
	if r := f.data("issues", blocked)["reason"]; r != "daily cost budget reached for the space" {
		t.Fatalf("reason = %v", r)
	}
}

func TestBudgetDayRolloverReadmits(t *testing.T) {
	f := budgetFixture(t)
	f.setBudget("spaces", f.space, object{"daily_tokens": 10})
	f.spend(f.space, f.agents["Kai"], 10, nil)
	id := f.goal("active")
	issueID := f.issue(id, "a", "Kai", "read")
	f.start(id)
	eventually(t, func() bool { return f.state("issues", issueID) == "blocked" })
	budgetNow = func() time.Time { return time.Now().Add(25 * time.Hour) }
	t.Cleanup(func() { budgetNow = time.Now })
	f.call("POST", "/issues/"+issueID+"/retry", object{}, 200)
	eventually(t, func() bool { return f.state("issues", issueID) == "done" })
}

func TestBudgetValidation(t *testing.T) {
	_, call := newAPI(t)
	for _, budget := range []any{object{"daily_tokens": -1}, object{"daily_cost": 1e7}, object{"daily_tokens": 1.5}, object{"daily_tokens": "5"}, object{"other": 1}, "x"} {
		call("POST", "/spaces", object{"name": "s", "budget": budget}, 400)
	}
	space := call("POST", "/spaces", object{"name": "s", "budget": object{"daily_tokens": 500, "daily_cost": 2.5}}, 201)
	if b := sub(space, "budget"); b["daily_tokens"] != 500.0 || b["daily_cost"] != 2.5 {
		t.Fatalf("space = %v", space)
	}
	call("POST", "/agents", object{"name": "A", "role": "r", "engine_id": "eng_fake", "budget": object{"daily_tokens": -5}}, 400)
}
