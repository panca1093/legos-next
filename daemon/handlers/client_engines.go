package handlers

import (
	"database/sql"
	"errors"
	"maps"
	"net/http"
	"os"
	"regexp"
	"slices"
	"strings"

	"factory/internal/acp"
)

var engineKey = regexp.MustCompile(`^[a-z][a-z0-9_-]{0,47}$`)
var engineEnvKey = regexp.MustCompile(`^[a-zA-Z_][a-zA-Z_0-9]*$`)

func customEngine(value object) acp.Engine {
	args, _ := parseList(value["args"])
	env := sub(value, "env")
	e := acp.Engine{Key: stringValue(value["key"]), Name: stringValue(value["name"]), Command: stringValue(value["command"]),
		Args: args, ReadOnly: value["read_only"] == true, Revision: stringValue(value["revision"])}
	for _, name := range slices.Sorted(maps.Keys(env)) {
		if ref, ok := env[name].(map[string]any); ok {
			if found, exists := os.LookupEnv(stringValue(ref["ref"])); exists {
				e.Env = append(e.Env, name+"="+found)
			}
		} else {
			e.Env = append(e.Env, name+"="+stringValue(env[name]))
		}
	}
	return e
}

func (d *Server) engine(id string) (acp.Engine, bool) {
	if e, ok := d.engines[id]; ok {
		return e, true
	}
	value, err := d.db.Get("custom_engines", id)
	if err != nil {
		if !errors.Is(err, sql.ErrNoRows) {
			d.log.Error("load custom engine", "id", id, "error", err)
		}
		return acp.Engine{}, false
	}
	return customEngine(value), true
}

func (d *Server) engineList() ([]object, error) {
	custom, err := d.db.List("custom_engines", "")
	if err != nil {
		return nil, err
	}
	items := make([]object, 0, len(d.engines)+len(custom))
	for _, value := range custom {
		items = append(items, customEngine(value).API())
	}
	for _, e := range d.engines {
		items = append(items, e.API())
	}
	slices.SortFunc(items, func(a, b object) int { return strings.Compare(stringValue(a["id"]), stringValue(b["id"])) })
	return items, nil
}

func validateEngine(input object, key, id string) (object, error) {
	name, command := strings.TrimSpace(stringValue(input["name"])), strings.TrimSpace(stringValue(input["command"]))
	if name == "" || len(name) > 64 || command == "" || len(command) > 1024 || strings.IndexByte(command, 0) >= 0 {
		return nil, bad("Set an engine name and executable")
	}
	if driver := stringValue(input["driver"]); driver != "" && driver != "acp" {
		return nil, bad("Custom engines must use ACP")
	}
	args, err := parseList(input["args"])
	if err != nil || len(args) > 64 {
		return nil, bad("args must contain at most 64 strings")
	}
	for _, arg := range args {
		if len(arg) > 4096 || strings.IndexByte(arg, 0) >= 0 {
			return nil, bad("Invalid engine argument")
		}
	}
	env := sub(input, "env")
	if input["env"] != nil && env == nil || len(env) > 64 {
		return nil, bad("env must be an object with at most 64 entries")
	}
	for name, value := range env {
		if !engineEnvKey.MatchString(name) || strings.HasPrefix(name, "FACTORY_") {
			return nil, bad("Invalid engine environment variable name")
		}
		switch v := value.(type) {
		case string:
			if len(v) > 4096 || strings.IndexByte(v, 0) >= 0 {
				return nil, bad("Invalid engine environment variable")
			}
		case map[string]any:
			if !engineEnvKey.MatchString(stringValue(v["ref"])) || strings.HasPrefix(stringValue(v["ref"]), "FACTORY_") {
				return nil, bad("Invalid environment reference")
			}
		default:
			return nil, bad("Environment entries must set a string or reference a daemon variable")
		}
	}
	return object{"id": id, "key": key, "name": name, "command": command, "args": args, "env": env,
		"read_only": input["read_only"] == true, "revision": newID("rev")}, nil
}

func (d *Server) createEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	input, err := body(w, r)
	if err != nil {
		return err
	}
	key := stringValue(input["key"])
	if key == "" {
		key = "custom_" + strings.ToLower(strings.TrimPrefix(newID("eng"), "eng_"))
	}
	if !engineKey.MatchString(key) {
		return bad("Use an engine key with lowercase letters, numbers, hyphens or underscores")
	}
	id := "eng_" + key
	d.mu.Lock()
	defer d.mu.Unlock()
	if _, exists := d.engine(id); exists {
		return conflict("This engine key is already registered")
	}
	value, err := validateEngine(input, key, id)
	if err != nil {
		return err
	}
	if _, err := d.db.Insert("custom_engines", "", value); err != nil {
		return err
	}
	reply(w, http.StatusCreated, customEngine(value).API())
	return nil
}

func (d *Server) updateEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	patch, err := body(w, r)
	if err != nil {
		return err
	}
	id := r.PathValue("engine_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	if _, builtIn := d.engines[id]; builtIn {
		return conflict("Built-in engines cannot be edited")
	}
	value, err := d.db.Get("custom_engines", id)
	if err != nil {
		return err
	}
	for _, field := range []string{"name", "command", "args", "env", "read_only", "driver"} {
		if v, ok := patch[field]; ok {
			value[field] = v
		}
	}
	value, err = validateEngine(value, stringValue(value["key"]), id)
	if err != nil {
		return err
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("UPDATE custom_engines SET data=? WHERE id=?", encode(value), id); err != nil {
			return err
		}
		_, err := tx.Exec("DELETE FROM engine_tests WHERE id=?", id)
		return err
	}); err != nil {
		return err
	}
	reply(w, 200, customEngine(value).API())
	return nil
}

func (d *Server) deleteEngine(w http.ResponseWriter, r *http.Request, _ string) error {
	id := r.PathValue("engine_id")
	d.mu.Lock()
	defer d.mu.Unlock()
	if _, builtIn := d.engines[id]; builtIn {
		return conflict("Built-in engines cannot be removed")
	}
	if _, err := d.db.Get("custom_engines", id); err != nil {
		return err
	}
	var used bool
	if err := d.db.QueryRow("SELECT EXISTS(SELECT 1 FROM agents WHERE json_extract(data,'$.engine_id')=?)", id).Scan(&used); err != nil {
		return err
	}
	if used {
		return conflict("Change the agents using this engine before removing it")
	}
	if err := d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("DELETE FROM custom_engines WHERE id=?", id); err != nil {
			return err
		}
		_, err := tx.Exec("DELETE FROM engine_tests WHERE id=?", id)
		return err
	}); err != nil {
		return err
	}
	w.WriteHeader(http.StatusNoContent)
	return nil
}
