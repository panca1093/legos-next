package store

import (
	"database/sql"
	"path/filepath"
	"strings"
	"testing"

	"factory/database/migrations"
)

func TestUpgradePreservesIssuesAndReplayReferences(t *testing.T) {
	path := filepath.Join(t.TempDir(), "node.db")
	legacy, err := sql.Open("sqlite3", path)
	if err != nil {
		t.Fatal(err)
	}
	initial := strings.Split(migrations.Initial(), "CREATE TABLE IF NOT EXISTS runs")[0]
	initial = strings.Replace(initial, "CREATE TABLE IF NOT EXISTS issues", "CREATE TABLE IF NOT EXISTS jobs", 1)
	if _, err := legacy.Exec(initial + `
		INSERT INTO spaces VALUES('s','','{}');
		INSERT INTO goals VALUES('g','s','active','{}');
		INSERT INTO jobs VALUES('job_existing','g','queued','{"id":"job_existing","state":"queued","needs":["impl"]}');
		INSERT INTO checks VALUES('c','g','running','{"spec":{"job_id":"job_existing"}}');
		INSERT INTO permissions VALUES('p','chat','pending','{"job_id":"job_existing"}');
		INSERT INTO events(topic,type,data) VALUES('goal:g','job.state_changed','{"job_id":"job_existing","from":"queued","to":"starting"}');
	`); err != nil {
		legacy.Close()
		t.Fatal(err)
	}
	if err := legacy.Close(); err != nil {
		t.Fatal(err)
	}

	for range 2 {
		db, err := Open(path)
		if err != nil {
			t.Fatal(err)
		}
		defer db.Close()
		issue, err := db.Get("issues", "job_existing")
		if err != nil || issue["state"] != "queued" || len(issue["blocked_by"].([]any)) != 1 || issue["needs"] != nil {
			t.Fatalf("migrated issue = %v, %v", issue, err)
		}
		runs, err := db.List("runs", "job_existing")
		if err != nil || len(runs) != 1 || runs[0]["state"] != "queued" || runs[0]["id"] != issue["run_id"] {
			t.Fatalf("migrated queued run = %v, %v", runs, err)
		}
		var issueID, from, to string
		if err := db.QueryRow("SELECT json_extract(data,'$.issue_id'),json_extract(data,'$.from'),json_extract(data,'$.to') FROM events WHERE type='issue.state_changed'").Scan(&issueID, &from, &to); err != nil || issueID != "job_existing" || from != "todo" || to != "in_progress" {
			t.Fatalf("migrated event: %q %q %q, %v", issueID, from, to, err)
		}
		var old bool
		if err := db.QueryRow("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='jobs')").Scan(&old); err != nil || old {
			t.Fatalf("legacy table exists: %v, %v", old, err)
		}
	}
}
