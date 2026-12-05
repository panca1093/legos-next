package handlers

import (
	"database/sql"
	"encoding/json"
	"fmt"

	"factory/internal/goal"
)

// Persist rule (docs/04-skeleton.md §3.3): the guarded state UPDATE and its event commit in one transaction.
func (d *Server) moveGoal(id string, from, to goal.GoalState, mutate func(object)) (object, error) {
	return d.move("goals", id, string(from), string(to), goal.CheckGoal(from, to), mutate, func(tx *sql.Tx, v object) error {
		change := object{"goal_id": id, "from": from, "to": to}
		for _, key := range []string{"outcome"} {
			if v[key] != nil {
				change[key] = v[key]
			}
		}
		if err := emit(tx, "goal:"+id, "goal.state_changed", change); err != nil {
			return err
		}
		if err := emit(tx, "space:"+stringValue(v["space_id"]), "goal.state_changed", change); err != nil {
			return err
		}
		return emit(tx, "session:"+stringValue(v["session_id"]), "goal.state_changed", change)
	})
}

func (d *Server) moveJob(id string, from, to goal.JobState, mutate func(object)) (object, error) {
	return d.move("jobs", id, string(from), string(to), goal.CheckJob(from, to), mutate, func(tx *sql.Tx, v object) error {
		change := object{"job_id": id, "from": from, "to": to, "attempt": v["attempt"]}
		if err := emit(tx, "goal:"+stringValue(v["goal_id"]), "job.state_changed", change); err != nil {
			return err
		}
		return emit(tx, "space:"+stringValue(v["space_id"]), "job.state_changed", change)
	})
}

func (d *Server) move(table, id, from, to string, allowed error, mutate func(object), publish func(*sql.Tx, object) error) (object, error) {
	if allowed != nil {
		return nil, conflict(allowed.Error())
	}
	var value object
	err := d.transaction(func(tx *sql.Tx) error {
		var raw string
		if err := tx.QueryRow("SELECT data FROM "+table+" WHERE id=? AND state=?", id, from).Scan(&raw); err != nil {
			if err == sql.ErrNoRows {
				return conflict(fmt.Sprintf("%s %s is not %s", table, id, from))
			}
			return err
		}
		if err := json.Unmarshal([]byte(raw), &value); err != nil {
			return err
		}
		value["state"] = to
		if mutate != nil {
			mutate(value)
		}
		if _, err := tx.Exec("UPDATE "+table+" SET state=?,data=? WHERE id=?", to, encode(value), id); err != nil {
			return err
		}
		return publish(tx, value)
	})
	return value, err
}
