package handlers

import (
	"errors"
	"testing"

	"factory/internal/goal"
)

func TestMoveGoalIsGuardedAndPublishes(t *testing.T) {
	d, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "s"}, 201)
	if _, err := d.db.Exec("INSERT INTO sessions(id,parent,data) VALUES('ses_1',?,'{}')", space["id"]); err != nil {
		t.Fatal(err)
	}
	value := object{"id": "gol_1", "space_id": space["id"], "session_id": "ses_1", "state": "proposed"}
	if _, err := d.db.Exec("INSERT INTO goals(id,parent,state,data) VALUES('gol_1',?,'proposed',?)", space["id"], encode(value)); err != nil {
		t.Fatal(err)
	}
	moved, err := d.moveGoal("gol_1", goal.Proposed, goal.Active, func(v object) { v["started_at"] = "now" })
	if err != nil || moved["state"] != "active" || moved["started_at"] != "now" {
		t.Fatalf("move failed: %v %v", moved, err)
	}
	var p problem
	if _, err := d.moveGoal("gol_1", goal.Proposed, goal.Active, nil); !errors.As(err, &p) || p.status != 409 {
		t.Fatalf("stale from-state must conflict: %v", err)
	}
	if _, err := d.moveGoal("gol_1", goal.Active, goal.Done, nil); !errors.As(err, &p) || p.status != 409 {
		t.Fatalf("unlisted transition must conflict: %v", err)
	}
	var events int
	if err := d.db.QueryRow("SELECT count(*) FROM events WHERE type='goal.state_changed'").Scan(&events); err != nil || events != 3 {
		t.Fatalf("want 3 events (goal, space, session), got %d %v", events, err)
	}
}
