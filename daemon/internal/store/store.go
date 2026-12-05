package store

import (
	"database/sql"
	"encoding/json"
	"net/url"
	"os"
	"path/filepath"

	"factory/database/migrations"

	vec "github.com/asg017/sqlite-vec-go-bindings/cgo"
	_ "github.com/mattn/go-sqlite3"
)

type Object map[string]any

type Store struct{ *sql.DB }

func Open(path string) (*Store, error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return nil, err
	}
	file, err := os.OpenFile(path, os.O_CREATE, 0o600)
	if err != nil {
		return nil, err
	}
	if err := file.Close(); err != nil {
		return nil, err
	}
	vec.Auto()
	dsn := (&url.URL{Scheme: "file", Path: path, RawQuery: "_journal_mode=WAL&_foreign_keys=on&_busy_timeout=5000&_txlock=immediate"}).String()
	db, err := sql.Open("sqlite3", dsn)
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	tx, err := db.Begin()
	if err == nil {
		defer tx.Rollback()
		_, err = tx.Exec(migrations.Initial())
		if err == nil {
			err = tx.Commit()
		}
	}
	if err != nil {
		db.Close()
		return nil, err
	}
	return &Store{DB: db}, nil
}

func ReadObject(row interface{ Scan(...any) error }) (Object, error) {
	var raw string
	if err := row.Scan(&raw); err != nil {
		return nil, err
	}
	var value Object
	if err := json.Unmarshal([]byte(raw), &value); err != nil {
		return nil, err
	}
	return value, nil
}

func (s *Store) Insert(table, parent string, value Object) (Object, error) {
	encoded, err := json.Marshal(value)
	if err != nil {
		return nil, err
	}
	_, err = s.DB.Exec("INSERT INTO "+table+"(id,parent,data) VALUES(?,?,?)", value["id"], parent, string(encoded))
	return value, err
}

func (s *Store) Get(table, id string) (Object, error) {
	return ReadObject(s.DB.QueryRow("SELECT data FROM "+table+" WHERE id=?", id))
}

func (s *Store) List(table, parent string) ([]Object, error) {
	query := "SELECT data FROM " + table
	var args []any
	if parent != "" {
		query += " WHERE parent=?"
		args = append(args, parent)
	}
	rows, err := s.DB.Query(query+" ORDER BY id", args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	values := []Object{}
	for rows.Next() {
		value, err := ReadObject(rows)
		if err != nil {
			return nil, err
		}
		values = append(values, value)
	}
	return values, rows.Err()
}
