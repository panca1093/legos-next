package handlers

import (
	"crypto/sha256"
	"database/sql"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"slices"
	"strings"
	"time"

	"factory/internal/acp"
)

func (d *Server) authenticate(r *http.Request) (string, error) {
	token, ok := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
	if ok && len(token) <= 128 {
		var device string
		digest := sha256.Sum256([]byte(token))
		err := d.db.QueryRow("SELECT id FROM devices WHERE digest=?", digest[:]).Scan(&device)
		if err == nil {
			return device, nil
		}
		if !errors.Is(err, sql.ErrNoRows) {
			return "", err
		}
	}
	return "", problem{401, "unauthenticated", "A paired device token is required"}
}

func (d *Server) pair(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	name, platform, code := stringValue(input["device_name"]), stringValue(input["platform"]), stringValue(input["code"])
	if strings.TrimSpace(name) == "" || len(name) > 64 || !slices.Contains([]string{"cli", "macos", "windows", "android", "ios"}, platform) {
		return bad("device_name and platform are required")
	}
	id, token := newID("dev"), secret(32)
	digest, codeDigest := sha256.Sum256([]byte(token)), sha256.Sum256([]byte(code))
	if err := d.transaction(func(tx *sql.Tx) error {
		used, err := tx.Exec("UPDATE pairing_codes SET used_at=? WHERE digest=? AND used_at IS NULL AND expires_at>?",
			time.Now().Unix(), codeDigest[:], time.Now().Unix())
		if err != nil {
			return err
		}
		if n, err := used.RowsAffected(); err != nil || n != 1 {
			if err != nil {
				return err
			}
			return bad("Invalid or expired pairing code")
		}
		_, err = tx.Exec("INSERT INTO devices(id,digest,name,platform) VALUES(?,?,?,?)", id, digest[:], name, platform)
		return err
	}); err != nil {
		return err
	}
	reply(w, 201, object{"device": object{"id": id, "name": name, "platform": platform}, "token": token})
	return nil
}

func (d *Server) NewPairingCode(createdBy string) (string, time.Time, error) {
	return d.db.NewPairingCode(createdBy)
}

func (d *Server) pairingCode(w http.ResponseWriter, r *http.Request, device string) error {
	code, expires, err := d.NewPairingCode(device)
	if err != nil {
		return err
	}
	reply(w, 201, object{"code": code, "expires_at": expires.UTC().Format(time.RFC3339), "qr_payload": "legos://pair?node=" + url.QueryEscape(r.Host) + "&code=" + code})
	return nil
}

func (d *Server) devices(w http.ResponseWriter, _ *http.Request, _ string) error {
	rows, err := d.db.Query("SELECT id,name,platform FROM devices WHERE digest IS NOT NULL ORDER BY id")
	if err != nil {
		return err
	}
	defer rows.Close()
	items := []object{}
	for rows.Next() {
		var id, name, platform string
		if err := rows.Scan(&id, &name, &platform); err != nil {
			return err
		}
		items = append(items, object{"id": id, "name": name, "platform": platform})
	}
	if err := rows.Err(); err != nil {
		return err
	}
	reply(w, 200, object{"items": items})
	return nil
}

func (d *Server) revoke(w http.ResponseWriter, r *http.Request, _ string) error {
	if err := d.transaction(func(tx *sql.Tx) error {
		result, err := tx.Exec("UPDATE devices SET digest=NULL WHERE id=? AND digest IS NOT NULL", r.PathValue("device_id"))
		if err != nil {
			return err
		}
		count, err := result.RowsAffected()
		if err == nil && count == 0 {
			return sql.ErrNoRows
		}
		return err
	}); err != nil {
		return err
	}
	reply(w, 204, nil)
	return nil
}

func (d *Server) node(w http.ResponseWriter, _ *http.Request, _ string) error {
	counts := object{"active_goals": 0}
	for _, table := range []string{"spaces", "agents", "worktrees"} {
		var count int
		if err := d.db.QueryRow("SELECT count(*) FROM " + table).Scan(&count); err != nil {
			return err
		}
		counts[table] = count
	}
	ready := 0
	engines, err := d.engineList()
	if err != nil {
		return err
	}
	for _, engine := range engines {
		if engine["installed"] == true {
			ready++
		}
	}
	reply(w, 200, object{"name": "Legos", "version": acp.Version, "acp_protocol_version": 1, "engines_ready": ready, "counts": counts})
	return nil
}

func (d *Server) listEngines(w http.ResponseWriter, _ *http.Request, _ string) error {
	engines, err := d.engineList()
	if err != nil {
		return err
	}
	reply(w, 200, object{"items": engines})
	return nil
}

func (d *Server) getEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	e, ok := d.engine(r.PathValue("engine_id"))
	if !ok {
		return sql.ErrNoRows
	}
	reply(w, 200, e.API())
	return nil
}

func (d *Server) testEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	e, ok := d.engine(r.PathValue("engine_id"))
	if !ok {
		return sql.ErrNoRows
	}
	var input object
	if r.ContentLength != 0 {
		var err error
		if input, err = body(w, r); err != nil {
			return err
		}
	}
	agentID, spaceID := stringValue(input["agent_id"]), stringValue(input["space_id"])
	if agentID != "" {
		if _, err := d.db.Get("agents", agentID); err != nil {
			return err
		}
	}
	var refs []skillRef
	if agentID != "" {
		var err error
		if refs, err = d.agentSkills(agentID); err != nil {
			return err
		}
	}
	var delivered []skillRef
	for _, ref := range refs {
		if ref.delivered() {
			delivered = append(delivered, ref)
		}
	}
	result, err := acp.TestSession(r.Context(), e, d.skillDirs(delivered))
	if r.Context().Err() == nil {
		d.mu.Lock()
		current, exists := d.engine(e.ID())
		if !exists || e.Revision != current.Revision {
			d.mu.Unlock()
			return conflict("The engine changed during its test")
		}
		_, writeErr := d.db.Exec("INSERT INTO engine_tests(id,passed) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET passed=excluded.passed", e.ID(), err == nil)
		d.mu.Unlock()
		if writeErr != nil {
			return writeErr
		}
	}
	if err != nil {
		w.Header().Set("Content-Type", "application/problem+json")
		w.WriteHeader(502)
		fmt.Fprintln(w, encode(object{"type": "about:blank", "status": 502, "title": http.StatusText(502), "code": "engine_error", "detail": err.Error(), "retryable": true}))
		return nil
	}
	result["welcome_started"] = false
	result["skills"] = skillListing(refs, result["available_commands"])
	if agentID != "" {
		started, err := d.welcome(agentID, spaceID, e.ID())
		if err != nil {
			return err
		}
		result["welcome_started"] = started
	}
	reply(w, 200, result)
	return nil
}
