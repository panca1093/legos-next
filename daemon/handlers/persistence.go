package handlers

import (
	"database/sql"
	"time"

	"factory/internal/acp"
)

func emit(tx *sql.Tx, topic, kind string, data any) error {
	_, err := tx.Exec("INSERT INTO events(topic,type,data) VALUES(?,?,?)", topic, kind, encode(data))
	return err
}

func (d *Server) transaction(work func(*sql.Tx) error) error {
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
	d.hub.Notify()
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
func (d *Server) frame(session, direction string, frame acp.Message, size int) {
	if session == "" {
		return
	}
	elapsed, method := time.Since(d.started).Nanoseconds(), frame.Method
	d.writer.Try(func(tx *sql.Tx) error {
		_, err := tx.Exec("INSERT INTO frames(session_id,dir,method,bytes,elapsed_ns) VALUES(?,?,?,?,?)", session, direction, method, size, elapsed)
		return err
	})
}

func (d *Server) span(session, agent, name string, start time.Time) {
	id, ms := newID("spn"), time.Since(start).Milliseconds()
	d.writer.Try(func(tx *sql.Tx) error {
		_, err := tx.Exec("INSERT INTO spans(id,session_id,agent_id,name,duration_ms) VALUES(?,?,?,?,?)", id, session, agent, name, ms)
		return err
	})
}
