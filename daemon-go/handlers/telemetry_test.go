package handlers

import (
	"math"
	"net/url"
	"strconv"
	"testing"
	"time"
)

func waitFor(t *testing.T, limit time.Duration, ok func() bool) {
	t.Helper()
	for deadline := time.Now().Add(limit); time.Now().Before(deadline); time.Sleep(20 * time.Millisecond) {
		if ok() {
			return
		}
	}
	t.Fatal("condition not met in time")
}

func TestRunsMetricsAndInjectedTTFT(t *testing.T) {
	usage := object{"inputTokens": 100, "outputTokens": 20, "totalTokens": 130}
	f := newIssueFixture(t, map[string]any{
		"Kai": [][]object{{{"sleep_ms": 2000}, {"text": "ready"}, {"cost": 0.25}, {"usage": usage}, report(object{"status": "done"})[0]}},
		"Mia": [][]object{{{"text": "hello"}, {"cost": 0.5}, {"usage": object{"inputTokens": 7, "outputTokens": 3}}}},
	}, "Kai", "Mia")
	goalID := f.goal("active")
	issueID := f.issue(goalID, "implement", "Kai", "read")
	f.start(goalID)
	chat := stringValue(f.call("POST", "/spaces/"+f.space+"/sessions", object{"mode": "none", "lead_agent_id": f.agents["Mia"]}, 201)["id"])
	f.call("POST", "/sessions/"+chat+"/messages", object{"text": "hi"}, 202)
	var runs []any
	waitFor(t, 15*time.Second, func() bool {
		runs, _ = f.call("GET", "/runs?space_id="+f.space, nil, 200)["items"].([]any)
		return len(runs) == 2 && f.state("issues", issueID) == "done" && runs[0].(map[string]any)["elapsed_ms"] != nil && runs[1].(map[string]any)["elapsed_ms"] != nil
	})
	byAgent := map[string]map[string]any{}
	for _, r := range runs {
		run := r.(map[string]any)
		byAgent[stringValue(run["agent_id"])] = run
	}
	issueRun, chatRun := byAgent[f.agents["Kai"]], byAgent[f.agents["Mia"]]
	if ttft, _ := issueRun["ttft_ms"].(float64); math.Abs(ttft-2000) > 100 {
		t.Fatalf("injected 2000 ms TTFT read %v", issueRun["ttft_ms"])
	}
	u := issueRun["usage"].(map[string]any)
	if u["input_tokens"] != 100.0 || u["output_tokens"] != 20.0 || u["total_tokens"] != 130.0 || issueRun["cost"] != 0.25 ||
		issueRun["issue_id"] != issueID || issueRun["wake_reason"] != "assigned" || issueRun["stop_reason"] != "end_turn" || issueRun["engine"] == nil {
		t.Fatalf("issue run = %v", issueRun)
	}
	u = chatRun["usage"].(map[string]any)
	if u["input_tokens"] != 7.0 || u["output_tokens"] != 3.0 || u["total_tokens"] != 10.0 || chatRun["cost"] != 0.5 ||
		chatRun["issue_id"] != nil || chatRun["wake_reason"] != "message" || chatRun["stop_reason"] != "end_turn" || chatRun["stderr_tail"] != "" {
		t.Fatalf("chat run = %v", chatRun)
	}
	one := f.call("GET", "/runs/"+stringValue(issueRun["id"]), nil, 200)
	if one["session_id"] == nil || one["permission_wait_ms"] != 0.0 {
		t.Fatalf("GET /runs/{id} = %v", one)
	}
	f.call("GET", "/runs/run_missing", nil, 404)
	if only := f.call("GET", "/runs?issue_id="+issueID, nil, 200)["items"].([]any); len(only) != 1 {
		t.Fatalf("issue_id filter = %v", only)
	}

	summary := f.call("GET", "/metrics/summary", nil, 200)
	if summary["cost"] != 0.75 || summary["runs"] != 2.0 || summary["tokens"] != 140.0 {
		t.Fatalf("summary = %v", summary)
	}
	if p95, _ := summary["ttft_p95_ms"].(float64); math.Abs(p95-2000) > 100 {
		t.Fatalf("TTFT p95 = %v", summary["ttft_p95_ms"])
	}
	var sum float64
	for _, r := range runs {
		sum += r.(map[string]any)["cost"].(float64)
	}
	if sum != summary["cost"] {
		t.Fatalf("summary cost %v, run costs sum %v", summary["cost"], sum)
	}
	if series := f.call("GET", "/metrics/latency?metric=ttft&agent_id="+f.agents["Kai"], nil, 200)["items"].([]any); len(series) != 1 || series[0].(map[string]any)["count"] != 1.0 {
		t.Fatalf("latency = %v", series)
	}
	f.call("GET", "/metrics/latency?metric=bogus", nil, 400)
	agents := f.call("GET", "/metrics/agents", nil, 200)["items"].([]any)
	if len(agents) != 2 {
		t.Fatalf("agents = %v", agents)
	}
	waitFor(t, 5*time.Second, func() bool {
		var n int
		return f.d.db.QueryRow("SELECT count(*) FROM events WHERE topic='node' AND type='metrics.tick'").Scan(&n) == nil && n > 0
	})
}

func TestActivityPaginatesByAfterSeq(t *testing.T) {
	_, call := newAPI(t)
	for i := range 5 {
		call("POST", "/agents", object{"name": "A" + strconv.Itoa(i), "role": "Dev", "engine_id": "eng_fake"}, 201)
	}
	waitFor(t, 5*time.Second, func() bool {
		items, _ := call("GET", "/activity?entity=agent&actor=you", nil, 200)["items"].([]any)
		return len(items) == 5
	})
	var all []string
	for after := "0"; ; {
		page := call("GET", "/activity?entity=agent&limit=2&after_seq="+url.QueryEscape(after), nil, 200)
		items := page["items"].([]any)
		for _, item := range items {
			all = append(all, stringValue(item.(map[string]any)["id"]))
		}
		if len(items) < 2 {
			break
		}
		after = strconv.Itoa(int(page["next_after_seq"].(float64)))
	}
	full := call("GET", "/activity?entity=agent", nil, 200)["items"].([]any)
	if len(all) != 5 || len(full) != 5 {
		t.Fatalf("paged %d, full %d", len(all), len(full))
	}
	for i, item := range full {
		if all[i] != stringValue(item.(map[string]any)["id"]) {
			t.Fatalf("page order differs at %d", i)
		}
	}
}
