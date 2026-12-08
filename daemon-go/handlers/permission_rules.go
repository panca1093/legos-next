package handlers

import (
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"net/http"
	"strings"

	"factory/internal/store"
)

type permissionRuleKey struct {
	agent, space, source, engine, kind, command, inputHash string
}

func (d *Server) ruleKey(sessionID, issueID, agent, engine, revision string, tool object) *permissionRuleKey {
	raw := sub(tool, "rawInput")
	command := strings.TrimSpace(stringValue(raw["command"]))
	if tool["kind"] != "execute" || command == "" || len(command) > 4096 || engine == "" {
		return nil
	}
	session, err := d.db.Get("sessions", sessionID)
	if err != nil {
		return nil
	}
	source := ""
	if treeID := stringValue(session["worktree_id"]); treeID != "" {
		tree, err := d.db.Get("worktrees", treeID)
		if err != nil {
			return nil
		}
		source = stringValue(tree["source_id"])
	}
	if issueID != "" {
		issue, err := d.db.Get("issues", issueID)
		if err != nil {
			return nil
		}
		source = stringValue(issue["source_id"])
	}
	hash := sha256.Sum256([]byte(revision + "\x00" + encode(raw)))
	return &permissionRuleKey{agent, stringValue(session["space_id"]), source, engine, "execute", command, hex.EncodeToString(hash[:])}
}

func insertPermissionRule(tx *sql.Tx, key *permissionRuleKey) error {
	_, err := tx.Exec(`INSERT INTO permission_rules (id,agent_id,space_id,source_id,engine_id,tool_kind,pattern,input_hash,created_at)
		VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT(agent_id,space_id,source_id,engine_id,tool_kind,input_hash) DO NOTHING`,
		newID("rul"), key.agent, key.space, key.source, key.engine, key.kind, key.command, key.inputHash, timestamp())
	return err
}

func (d *Server) matchingRule(key *permissionRuleKey) string {
	if key == nil {
		return ""
	}
	var id string
	if err := d.db.QueryRow(`SELECT id FROM permission_rules WHERE agent_id=? AND space_id=? AND source_id=?
		AND engine_id=? AND tool_kind=? AND input_hash=?`, key.agent, key.space, key.source, key.engine, key.kind, key.inputHash).Scan(&id); err != nil {
		return ""
	}
	return id
}

func (d *Server) listPermissionRules(w http.ResponseWriter, _ *http.Request, _ string) error {
	rows, err := d.db.Query(`SELECT json_object('id',id,'agent_id',agent_id,'space_id',space_id,'source_id',NULLIF(source_id,''),
		'engine_id',engine_id,'tool_kind',tool_kind,'pattern',pattern,'created_at',created_at)
		FROM permission_rules ORDER BY created_at DESC,id DESC`)
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		item, err := store.ReadObject(rows)
		if err != nil {
			return err
		}
		items = append(items, item)
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) deletePermissionRule(w http.ResponseWriter, r *http.Request, _ string) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	result, err := d.db.Exec("DELETE FROM permission_rules WHERE id=?", r.PathValue("rule_id"))
	if err != nil {
		return err
	}
	n, err := result.RowsAffected()
	if err != nil {
		return err
	}
	if n == 0 {
		return sql.ErrNoRows
	}
	w.WriteHeader(http.StatusNoContent)
	return nil
}
