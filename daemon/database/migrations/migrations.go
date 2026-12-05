package migrations

import (
	"database/sql"
	_ "embed"
)

//go:embed 001_m1.sql
var initial string

func Initial() string { return initial }

//go:embed 002_m25.sql
var issueUpgrade string

//go:embed 003_agentchat.sql
var agentChat string

func Apply(tx *sql.Tx) error {
	if _, err := tx.Exec(initial); err != nil {
		return err
	}
	if _, err := tx.Exec(agentChat); err != nil {
		return err
	}
	var legacy bool
	if err := tx.QueryRow("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='jobs')").Scan(&legacy); err != nil {
		return err
	}
	if legacy {
		_, err := tx.Exec(issueUpgrade)
		return err
	}
	return nil
}
