package migrations

import (
	"database/sql"
	"embed"
	"sort"
)

//go:embed 0*.sql
var files embed.FS

func Initial() string { return read("001_m1.sql") }

func read(name string) string {
	b, err := files.ReadFile(name)
	if err != nil {
		panic(err)
	}
	return string(b)
}

// Every file after 002 must be idempotent (IF NOT EXISTS); 002 runs only on a v0.2 database.
func Apply(tx *sql.Tx) error {
	if _, err := tx.Exec(Initial()); err != nil {
		return err
	}
	var legacy bool
	if err := tx.QueryRow("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='jobs')").Scan(&legacy); err != nil {
		return err
	}
	if legacy {
		if _, err := tx.Exec(read("002_m25.sql")); err != nil {
			return err
		}
	}
	entries, err := files.ReadDir(".")
	if err != nil {
		return err
	}
	names := make([]string, 0, len(entries))
	for _, e := range entries {
		if n := e.Name(); n > "002_m25.sql" {
			names = append(names, n)
		}
	}
	sort.Strings(names)
	for _, n := range names {
		if _, err := tx.Exec(read(n)); err != nil {
			return err
		}
	}
	return nil
}
