package handlers

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"strings"

	"factory/internal/mcp"
	"factory/internal/store"
)

func (d *Server) askUser(_ context.Context, session mcp.Session, args json.RawMessage) (any, error) {
	if session.SessionID == "" || session.AgentChat != "" {
		return nil, &mcp.ToolError{Code: "forbidden", Message: "Questions must belong to a space session"}
	}
	var in struct {
		Question string   `json:"question"`
		Options  []string `json:"options"`
	}
	if err := json.Unmarshal(args, &in); err != nil {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "Expected a question and optional answer choices"}
	}
	in.Question = strings.TrimSpace(in.Question)
	if in.Question == "" || len(in.Question) > 4000 || len(in.Options) > 8 {
		return nil, &mcp.ToolError{Code: "validation_failed", Message: "Use a question of up to 4000 bytes and at most eight options"}
	}
	if in.Options == nil {
		in.Options = []string{}
	}
	for _, option := range in.Options {
		if strings.TrimSpace(option) == "" || len(option) > 256 {
			return nil, &mcp.ToolError{Code: "validation_failed", Message: "Each answer option must contain 1–256 bytes"}
		}
	}
	id := newID("ask")
	value := object{"id": id, "session_id": session.SessionID, "issue_id": session.IssueID, "agent_id": session.AgentID,
		"question": in.Question, "options": in.Options, "state": "pending", "created_at": timestamp()}
	msg := newMessage(session.SessionID, object{"kind": "system"}, questionPart(value))
	value["message_id"] = msg["id"]
	err := d.transaction(func(tx *sql.Tx) error {
		result, err := tx.Exec(`INSERT INTO questions(id,session_id,issue_id,state,data) VALUES (?,?,?,'pending',?)
			ON CONFLICT(session_id,issue_id) WHERE state='pending' DO NOTHING`, id, session.SessionID, session.IssueID, encode(value))
		if err != nil {
			return err
		}
		n, err := result.RowsAffected()
		if err != nil {
			return err
		}
		if n == 0 {
			return &mcp.ToolError{Code: "invalid_transition", Message: "The current question is still waiting for an answer"}
		}
		if err := addMessage(tx, msg); err != nil {
			return err
		}
		return emit(tx, "needs", "question.requested", value)
	})
	if err != nil {
		return nil, err
	}
	return object{"question_id": id, "state": "pending", "instruction": "End the turn and wait for the user's answer."}, nil
}

func questionPart(value object) object {
	part := object{"type": "card", "card": "question", "ref": value["id"]}
	for _, key := range []string{"question", "options", "state", "answer", "issue_id"} {
		if v := value[key]; v != nil {
			part[key] = v
		}
	}
	return part
}

func resolveQuestion(tx *sql.Tx, selector, id, state, answer string) error {
	field := "id"
	if selector == "issue" {
		field = "issue_id"
	}
	value, err := store.ReadObject(tx.QueryRow("SELECT data FROM questions WHERE "+field+"=? AND state='pending'", id))
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	value["state"] = state
	if answer != "" {
		value["answer"] = answer
	}
	if _, err := tx.Exec("UPDATE questions SET state=?,data=? WHERE id=?", state, encode(value), value["id"]); err != nil {
		return err
	}
	message, err := store.ReadObject(tx.QueryRow("SELECT data FROM messages WHERE id=?", value["message_id"]))
	if err != nil {
		return err
	}
	message["parts"] = []object{questionPart(value)}
	if err := updateMessage(tx, "message.completed", message, message); err != nil {
		return err
	}
	return emit(tx, "needs", "question.resolved", value)
}

func (d *Server) listQuestions(w http.ResponseWriter, r *http.Request, _ string) error {
	where, args := filters(r, map[string]string{"session_id": "session_id"})
	rows, err := d.db.Query("SELECT data FROM questions WHERE state='pending'"+where+" ORDER BY id", args...)
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		value, err := store.ReadObject(rows)
		if err != nil {
			return err
		}
		items = append(items, value)
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}
