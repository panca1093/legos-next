package handlers

import (
	"testing"
	"time"
)

func routineCount(t *testing.T, d *Server) int {
	t.Helper()
	var n int
	if err := d.db.QueryRow("SELECT count(*) FROM issues WHERE json_extract(data,'$.wake_reason')='schedule'").Scan(&n); err != nil {
		t.Fatal(err)
	}
	return n
}

func TestRoutinesFireOncePerOccurrenceAndNeverReplay(t *testing.T) {
	d, call := newAPI(t)
	space := stringValue(call("POST", "/spaces", object{"name": "s"}, 201)["id"])
	agent := stringValue(call("POST", "/agents", object{"name": "Kai", "role": "Builder", "engine_id": "eng_fake", "can_lead": true}, 201)["id"])
	path := "/spaces/" + space + "/routines"
	call("POST", path, object{"agent_id": agent, "title": "t", "cron": "61 * * * *"}, 400)
	call("POST", path, object{"agent_id": agent, "title": "t", "cron": "0 2 * *"}, 400)
	call("POST", path, object{"agent_id": agent, "title": "t", "cron": "*/0 * * * *"}, 400)
	call("POST", path, object{"agent_id": "agt_none", "title": "t", "cron": "0 2 * * *"}, 400)
	created := call("POST", path, object{"agent_id": agent, "title": "Nightly", "brief": "summarise", "cron": "0 2 * * *"}, 201)
	if created["enabled"] != true || len(call("GET", path, nil, 200)["items"].([]any)) != 1 {
		t.Fatalf("created %v", created)
	}
	night := func(day, hour, minute int) time.Time { return time.Date(2026, 12, day, hour, minute, 7, 0, time.UTC) }
	tick := func(at time.Time) {
		t.Helper()
		if err := d.fireRoutines(at); err != nil {
			t.Fatal(err)
		}
	}
	for day := 1; day <= 3; day++ {
		tick(night(day, 1, 59))
		tick(night(day, 2, 0))
		tick(night(day, 2, 0))
		if got := routineCount(t, d); got != day {
			t.Fatalf("night %d: %d issues", day, got)
		}
	}
	tick(night(6, 12, 0))
	if got := routineCount(t, d); got != 3 {
		t.Fatalf("downtime replayed: %d issues", got)
	}
	tick(night(7, 2, 0))
	if got := routineCount(t, d); got != 4 {
		t.Fatalf("next night: %d issues", got)
	}
	var reason string
	d.db.QueryRow("SELECT json_extract(data,'$.agent_id') FROM issues WHERE json_extract(data,'$.wake_reason')='schedule' LIMIT 1").Scan(&reason)
	if reason != agent {
		t.Fatalf("assignee %q", reason)
	}
	call("PATCH", "/routines/"+stringValue(created["id"]), object{"enabled": false}, 412)
	call("DELETE", "/routines/"+stringValue(created["id"]), nil, 204)
	tick(night(8, 2, 0))
	if got := routineCount(t, d); got != 4 {
		t.Fatalf("deleted routine fired: %d issues", got)
	}
}

func TestCronMatching(t *testing.T) {
	for _, c := range []struct {
		spec string
		at   time.Time
		want bool
	}{
		{"*/15 9-17 * * 1-5", time.Date(2026, 12, 7, 9, 30, 0, 0, time.UTC), true},
		{"*/15 9-17 * * 1-5", time.Date(2026, 12, 6, 9, 30, 0, 0, time.UTC), false},
		{"0 0 1,15 * 0", time.Date(2026, 12, 6, 0, 0, 0, 0, time.UTC), true},
		{"0 0 1,15 * 7", time.Date(2026, 12, 6, 0, 0, 0, 0, time.UTC), true},
	} {
		spec, err := parseCron(c.spec)
		if err != nil || spec.matches(c.at) != c.want {
			t.Errorf("%s at %v: %v %v", c.spec, c.at, spec.matches(c.at), err)
		}
	}
}

func TestRoutineGoalReachesMet(t *testing.T) {
	f := newIssueFixture(t, map[string]any{"Kai": [][]object{report(object{"status": "done", "summary": "ok"})}}, "Kai")
	f.d.checker = checker{f.d}
	rt := f.call("POST", "/spaces/"+f.space+"/routines", object{"agent_id": f.agents["Kai"], "title": "Nightly", "cron": "0 2 * * *"}, 201)
	if err := f.d.fireRoutines(time.Date(2026, 12, 1, 2, 0, 7, 0, time.UTC)); err != nil {
		t.Fatal(err)
	}
	eventually(t, func() bool {
		var state string
		return f.d.db.QueryRow("SELECT state FROM goals WHERE json_extract(data,'$.origin.routine_id')=?", rt["id"]).Scan(&state) == nil && state == "met"
	})
}
