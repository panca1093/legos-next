package main

import (
	"crypto/rand"
	"database/sql"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"math/big"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"time"

	vec "github.com/asg017/sqlite-vec-go-bindings/cgo"
	_ "github.com/mattn/go-sqlite3"
)

type object map[string]any

const schema = `
CREATE TABLE IF NOT EXISTS devices(id TEXT PRIMARY KEY, digest BLOB UNIQUE, name TEXT NOT NULL, platform TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS spaces(id TEXT PRIMARY KEY, parent TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sources(id TEXT PRIMARY KEY, parent TEXT NOT NULL REFERENCES spaces(id), data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agents(id TEXT PRIMARY KEY, parent TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS worktrees(id TEXT PRIMARY KEY, parent TEXT NOT NULL REFERENCES sources(id), data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, parent TEXT NOT NULL REFERENCES spaces(id), data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE NOT NULL, session_id TEXT NOT NULL REFERENCES sessions(id), data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, topic TEXT NOT NULL, type TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS permissions(id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions(id), state TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS idempotency(session_id TEXT NOT NULL REFERENCES sessions(id), device_id TEXT NOT NULL, key TEXT NOT NULL, text TEXT NOT NULL, response TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(session_id,device_id,key));
CREATE TABLE IF NOT EXISTS frames(id INTEGER PRIMARY KEY, session_id TEXT NOT NULL, dir TEXT NOT NULL, method TEXT, bytes INTEGER NOT NULL, elapsed_ns INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS spans(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, agent_id TEXT NOT NULL, name TEXT NOT NULL, duration_ms INTEGER NOT NULL);
`

func openStore(path string) (*sql.DB, error) {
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
		_, err = tx.Exec(schema)
		if err == nil {
			err = tx.Commit()
		}
	}
	if err != nil {
		db.Close()
		return nil, err
	}
	return db, nil
}

func newID(prefix string) string {
	const alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
	var raw [16]byte
	millis := uint64(time.Now().UnixMilli())
	for i := 5; i >= 0; i-- {
		raw[i] = byte(millis)
		millis >>= 8
	}
	if _, err := rand.Read(raw[6:]); err != nil {
		panic(err)
	}
	n := new(big.Int).SetBytes(raw[:])
	var encoded [26]byte
	for i := len(encoded) - 1; i >= 0; i-- {
		encoded[i] = alphabet[n.Uint64()&31]
		n.Rsh(n, 5)
	}
	return prefix + "_" + string(encoded[:])
}

func secret(size int) string {
	data := make([]byte, size)
	if _, err := rand.Read(data); err != nil {
		panic(err)
	}
	return base64.RawURLEncoding.EncodeToString(data)
}

func timestamp() string { return time.Now().UTC().Format("2006-01-02T15:04:05.000Z") }

func encode(v any) string {
	data, err := json.Marshal(v)
	if err != nil {
		panic(err)
	}
	return string(data)
}

func stringValue(v any) string {
	s, _ := v.(string)
	return s
}

func readObject(row interface{ Scan(...any) error }) (object, error) {
	var raw string
	if err := row.Scan(&raw); err != nil {
		return nil, err
	}
	var value object
	if err := json.Unmarshal([]byte(raw), &value); err != nil {
		return nil, err
	}
	return value, nil
}

func (d *daemon) insert(table, parent string, value object) (object, error) {
	_, err := d.db.Exec("INSERT INTO "+table+"(id,parent,data) VALUES(?,?,?)", value["id"], parent, encode(value))
	return value, err
}

func (d *daemon) get(table, id string) (object, error) {
	return readObject(d.db.QueryRow("SELECT data FROM "+table+" WHERE id=?", id))
}

func (d *daemon) list(table, parent string) ([]object, error) {
	query := "SELECT data FROM " + table
	var args []any
	if parent != "" {
		query += " WHERE parent=?"
		args = append(args, parent)
	}
	rows, err := d.db.Query(query+" ORDER BY id", args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	values := []object{}
	for rows.Next() {
		value, err := readObject(rows)
		if err != nil {
			return nil, err
		}
		values = append(values, value)
	}
	return values, rows.Err()
}

func emit(tx *sql.Tx, topic, kind string, data any) error {
	_, err := tx.Exec("INSERT INTO events(topic,type,data) VALUES(?,?,?)", topic, kind, encode(data))
	return err
}

func (d *daemon) transaction(work func(*sql.Tx) error) error {
	tx, err := d.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if err := work(tx); err != nil {
		return err
	}
	if err := tx.Commit(); err != nil {
		return err
	}
	d.eventMu.Lock()
	close(d.changed)
	d.changed = make(chan struct{})
	d.eventMu.Unlock()
	return nil
}

func addMessage(tx *sql.Tx, message object) error {
	result, err := tx.Exec("INSERT INTO messages(id,session_id,data) VALUES(?,?,?)",
		message["id"], message["session_id"], "{}")
	if err != nil {
		return err
	}
	seq, err := result.LastInsertId()
	if err != nil {
		return err
	}
	message["seq"] = seq
	return updateMessage(tx, "message.created", message, message)
}

func updateMessage(tx *sql.Tx, kind string, message, data object) error {
	if _, err := tx.Exec("UPDATE messages SET data=? WHERE id=?", encode(message), message["id"]); err != nil {
		return err
	}
	return emit(tx, "session:"+stringValue(message["session_id"]), kind, data)
}

func newMessage(session string, author object, parts ...object) object {
	if parts == nil {
		parts = []object{}
	}
	return object{"id": newID("msg"), "session_id": session, "created_at": timestamp(), "author": author, "parts": parts}
}

func (d *daemon) recoverPermissions() error {
	return d.transaction(func(tx *sql.Tx) error {
		rows, err := tx.Query("SELECT data FROM permissions WHERE state='pending'")
		if err != nil {
			return err
		}
		var pending []object
		for rows.Next() {
			permission, err := readObject(rows)
			if err != nil {
				rows.Close()
				return err
			}
			pending = append(pending, permission)
		}
		if err := rows.Err(); err != nil {
			rows.Close()
			return err
		}
		rows.Close()
		for _, permission := range pending {
			if err := resolvePermission(tx, permission, "cancelled", "", ""); err != nil {
				return err
			}
		}
		return nil
	})
}

func (d *daemon) frame(session, direction string, frame rpcMessage, size int) {
	if session == "" {
		return
	}
	if _, err := d.db.Exec("INSERT INTO frames(session_id,dir,method,bytes,elapsed_ns) VALUES(?,?,?,?,?)",
		session, direction, frame.Method, size, time.Since(d.started).Nanoseconds()); err != nil {
		d.log.Error("record frame", "error", err)
	}
}

func (d *daemon) span(session, agent, name string, start time.Time) {
	if _, err := d.db.Exec("INSERT INTO spans(id,session_id,agent_id,name,duration_ms) VALUES(?,?,?,?,?)",
		newID("spn"), session, agent, name, time.Since(start).Milliseconds()); err != nil {
		d.log.Error("record span", "error", err)
	}
}

var errBadInput = errors.New("invalid input")

func parseList(value any) ([]string, error) {
	raw, ok := value.([]any)
	if value == nil {
		return nil, nil
	}
	if !ok {
		return nil, errBadInput
	}
	values := make([]string, 0, len(raw))
	for _, item := range raw {
		s, ok := item.(string)
		if !ok || strings.TrimSpace(s) == "" {
			return nil, fmt.Errorf("%w: expected a list of strings", errBadInput)
		}
		values = append(values, s)
	}
	return values, nil
}
