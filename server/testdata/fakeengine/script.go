package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

// Script file (LEGOS_FAKE_SCRIPT): {"<agent name>": [[step, …], …]}; "<agent name>/home" scripts that agent's home chat (G5) instead. The Nth prompt runs the Nth turn; the last repeats.
// LEGOS_FAKE_AUTH_LOG records the credentials that arrived: "authenticate <methodId> <_meta.apiKey>" and, at session/new, "env <NAME>=<value>" for each name in LEGOS_FAKE_AUTH_ENV (comma separated).
// LEGOS_FAKE_SKILL_DIRS makes the engine say that it takes skill folders.
// LEGOS_FAKE_NEW_LOG records session/new params with the skills found in them (foundSkills: name to text); available_commands_update lists those skills (or LEGOS_FAKE_COMMANDS).
// Steps: {"skills":true} (say the skills that were found) {"spoil_skills":true} (overwrite them) {"text":"…"} {"write":{"path":"…","content":"…"}} {"sleep_ms":N}
//
//	{"crash":"…"} (writes it to stderr and exits in the middle of the turn)
//	{"permission":{"kind":"execute","title":"…"}} {"mcp":"tool","args":{…}} ("$last_draft_id" in args = the draft id the previous mcp call returned) {"stop":"end_turn"} {"usage":{"totalTokens":N}}
type step struct {
	Text       string                          `json:"text"`
	Write      *struct{ Path, Content string } `json:"write"`
	SleepMS    int                             `json:"sleep_ms"`
	WaitFor    string                          `json:"wait_for"`
	Permission *struct {
		Kind, Title string
		Write       *struct{ Path, Content string } // done only when the user allows it
	} `json:"permission"`
	MCP         string         `json:"mcp"`
	Quiet       bool           `json:"quiet"`
	Args        any            `json:"args"`
	Stop        string         `json:"stop"`
	Skills      bool           `json:"skills"`
	SpoilSkills bool           `json:"spoil_skills"`
	Absent      string         `json:"absent"`
	Usage       map[string]any `json:"usage"`
	Tool        map[string]any `json:"tool"`
	Cost        float64        `json:"cost"`
	Crash       string         `json:"crash"`
}

func logAuth(line string) {
	path := os.Getenv("LEGOS_FAKE_AUTH_LOG")
	if path == "" {
		return
	}
	if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
		fmt.Fprintln(f, line)
		f.Close()
	}
}

var agentName = regexp.MustCompile(`Agent: ([^\n(]+) \(`)

func runScripted() {
	scan := bufio.NewScanner(os.Stdin)
	scan.Buffer(make([]byte, 64<<10), 16<<20)
	read := func() (Message, bool) {
		if !scan.Scan() {
			return Message{}, false
		}
		var msg Message
		if json.Unmarshal(scan.Bytes(), &msg) != nil {
			os.Exit(2)
		}
		return msg, true
	}
	write := func(msg Message) {
		msg.JSONRPC = "2.0"
		if json.NewEncoder(os.Stdout).Encode(msg) != nil {
			os.Exit(2)
		}
	}
	update := func(text string) {
		write(Message{Method: "session/update", Params: Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
			"sessionUpdate": "agent_message_chunk", "content": map[string]any{"type": "text", "text": text}}})})
	}
	var script map[string][][]step
	raw, err := os.ReadFile(os.Getenv("LEGOS_FAKE_SCRIPT"))
	if err != nil || json.Unmarshal(raw, &script) != nil {
		os.Exit(2)
	}
	var mcpURL, mcpAuth string
	var skillDirs []string
	var turns [][]step
	agent := ""
	prompts, cwd, cumulative, lastDraft := 0, "", 0.0, ""
	cwd, _ = os.Getwd()
	models, currentModel := loadFakeModels()
	effort := "low"
	configOptions := func() []map[string]any {
		if len(models) == 0 {
			return nil
		}
		opts := make([]map[string]any, 0, len(models))
		for _, m := range models {
			opts = append(opts, map[string]any{"value": m.ID, "name": m.Name})
		}
		return []map[string]any{{"id": "effort", "type": "select", "category": "thought_level", "currentValue": effort, "options": []map[string]any{{"value": "low"}, {"value": "high"}}}, {"id": "model", "category": "model", "type": "select", "currentValue": currentModel, "options": opts}}
	}
	for msg, ok := read(); ok; msg, ok = read() {
		if path := os.Getenv("LEGOS_FAKE_LOG"); path != "" {
			if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
				fmt.Fprintln(f, msg.Method)
				f.Close()
			}
		}
		switch msg.Method {
		case "initialize":
			session := map[string]any{}
			if os.Getenv("LEGOS_FAKE_SKILL_DIRS") != "" {
				session["additionalDirectories"] = map[string]any{} // as the protocol and the real engines have it
			}
			write(Message{ID: msg.ID, Result: Raw(map[string]any{"protocolVersion": 1, "agentCapabilities": map[string]any{
				"mcpCapabilities":     map[string]any{"http": true},
				"sessionCapabilities": session}})})
		case "authenticate":
			var auth struct {
				MethodID string `json:"methodId"`
				Meta     struct {
					APIKey string `json:"apiKey"`
				} `json:"_meta"`
			}
			_ = json.Unmarshal(msg.Params, &auth)
			logAuth(fmt.Sprintf("authenticate %s %s", auth.MethodID, auth.Meta.APIKey))
			write(Message{ID: msg.ID, Result: Raw(map[string]any{})})
		case "session/new", "session/load":
			for _, name := range strings.Split(os.Getenv("LEGOS_FAKE_AUTH_ENV"), ",") {
				if name != "" {
					logAuth(fmt.Sprintf("env %s=%s", name, os.Getenv(name)))
				}
			}
			if reason := os.Getenv("LEGOS_FAKE_FAIL_NEW"); reason != "" {
				write(Message{ID: msg.ID, Error: &RPCError{Code: -32000, Message: reason}})
				continue
			}
			var params struct {
				AdditionalDirectories []string `json:"additionalDirectories"`
				MCPServers            []struct {
					URL     string                         `json:"url"`
					Headers []struct{ Name, Value string } `json:"headers"`
				} `json:"mcpServers"`
			}
			_ = json.Unmarshal(msg.Params, &params)
			skillDirs = params.AdditionalDirectories
			if len(params.MCPServers) > 0 {
				mcpURL = params.MCPServers[0].URL
				for _, h := range params.MCPServers[0].Headers {
					if h.Name == "Authorization" {
						mcpAuth = h.Value
					}
				}
			}
			res := map[string]any{"sessionId": "fixture"}
			if opts := configOptions(); len(opts) > 0 {
				res["configOptions"] = opts
			}
			write(Message{ID: msg.ID, Result: Raw(res)})
			if path := os.Getenv("LEGOS_FAKE_NEW_LOG"); path != "" {
				if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
					var frame map[string]any
					_ = json.Unmarshal(msg.Params, &frame)
					found := map[string]string{}
					for _, file := range skillFiles(skillDirs) {
						text, _ := os.ReadFile(file)
						found[skillName(file)] = string(text)
					}
					frame["foundSkills"] = found
					fmt.Fprintf(f, "%s\n", Raw(frame))
					f.Close()
				}
			}
			commands, override := []map[string]any{}, os.Getenv("LEGOS_FAKE_COMMANDS")
			for _, file := range skillFiles(skillDirs) {
				commands = append(commands, map[string]any{"name": skillName(file), "description": "skill"})
			}
			if override != "" {
				commands = []map[string]any{{"name": override, "description": "other"}}
			}
			if len(commands) > 0 {
				write(Message{Method: "session/update", Params: Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
					"sessionUpdate": "available_commands_update", "availableCommands": commands}})})
			}
		case "session/set_config_option":
			var args struct{ Value, ConfigID string }
			_ = json.Unmarshal(msg.Params, &args)
			if args.ConfigID == "effort" {
				effort = args.Value
			} else if args.Value != "" {
				currentModel = args.Value
			}
			if path := os.Getenv("LEGOS_FAKE_LOG"); path != "" {
				if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
					fmt.Fprintf(f, "model:%s\n", currentModel)
					f.Close()
				}
			}
			res := map[string]any{}
			if opts := configOptions(); len(opts) > 0 {
				res["configOptions"] = opts
			}
			write(Message{ID: msg.ID, Result: Raw(res)})
		case "session/set_model":
			var args struct {
				ModelID string `json:"modelId"`
			}
			_ = json.Unmarshal(msg.Params, &args)
			if args.ModelID != "" {
				currentModel = args.ModelID
			}
			write(Message{ID: msg.ID, Result: Raw(map[string]any{})})
		case "session/prompt":
			if path := os.Getenv("LEGOS_FAKE_PROMPT_LOG"); path != "" {
				if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
					fmt.Fprintf(f, "%s\n", msg.Params)
					f.Close()
				}
			}
			var p struct{ Prompt []struct{ Text string } }
			_ = json.Unmarshal(msg.Params, &p)
			var text strings.Builder
			for _, part := range p.Prompt {
				text.WriteString(part.Text)
			}
			if prompts == 0 {
				if m := agentName.FindStringSubmatch(text.String()); m != nil {
					agent, turns = m[1], script[m[1]]
					if home := script[m[1]+"/home"]; home != nil && strings.Contains(text.String(), "user's home chat") {
						turns = home
					}
				}
			}
			var steps []step
			if len(turns) > 0 {
				steps = turns[min(prompts, len(turns)-1)]
			}
			// "<agent>/home if <text>": the turn whose text the user's message contains wins, so a restarted engine process still answers the right message.
			user := text.String()
			if i := strings.LastIndex(user, "\nTask\n"); i >= 0 {
				user = user[i+len("\nTask\n"):]
			}
			for key, keyed := range script {
				if rest, ok := strings.CutPrefix(key, agent+"/home if "); ok && agent != "" && len(keyed) > 0 && strings.Contains(user, rest) {
					steps = keyed[0]
				}
			}
			if id := draftID.FindString(user); id != "" {
				lastDraft = id
			}
			prompts++
			reason := "end_turn"
			var usage map[string]any
		run:
			for _, s := range steps {
				switch {
				case s.Text != "":
					update(s.Text)
				case s.Tool != nil:
					write(Message{Method: "session/update", Params: Raw(map[string]any{"sessionId": "fixture", "update": s.Tool})})
				case s.Write != nil:
					path := filepath.Join(cwd, s.Write.Path)
					_ = os.MkdirAll(filepath.Dir(path), 0o755)
					if os.WriteFile(path, []byte(s.Write.Content), 0o644) != nil {
						os.Exit(2)
					}
				case s.SleepMS > 0:
					time.Sleep(time.Duration(s.SleepMS) * time.Millisecond)
				case s.WaitFor != "":
					// At most 60 s, so that a test that dies leaves no engine behind.
					for range 3000 {
						if _, err := os.Stat(s.WaitFor); err == nil {
							break
						}
						time.Sleep(20 * time.Millisecond)
					}
				case s.Permission != nil:
					id := fmt.Sprintf("perm-%d", prompts)
					write(Message{ID: Raw(id), Method: "session/request_permission", Params: Raw(map[string]any{
						"sessionId": "fixture", "toolCall": map[string]any{"toolCallId": id, "kind": s.Permission.Kind, "title": s.Permission.Title},
						"options": []map[string]any{{"optionId": "yes", "name": "Allow once", "kind": "allow_once"}, {"optionId": "no", "name": "Reject", "kind": "reject_once"}}})})
					for {
						answer, ok := read()
						if !ok {
							os.Exit(0)
						}
						if answer.Method == "session/cancel" {
							reason = "cancelled"
							break run
						}
						if string(answer.ID) == `"`+id+`"` {
							if !bytes.Contains(answer.Result, []byte(`"optionId":"yes"`)) {
								update("Permission rejected.")
							} else if w := s.Permission.Write; w != nil && os.WriteFile(filepath.Join(cwd, w.Path), []byte(w.Content), 0o644) != nil {
								os.Exit(2)
							}
							break
						}
					}
				case s.MCP != "":
					reply := callMCP(mcpURL, mcpAuth, s.MCP, withDraftID(s.Args, lastDraft))
					if m := draftID.FindString(reply); m != "" {
						lastDraft = m
					}
					if !s.Quiet || !strings.HasPrefix(reply, "MCP ok:") {
						update(reply)
					}
				case s.Skills:
					for _, file := range skillFiles(skillDirs) {
						text, _ := os.ReadFile(file)
						update("skill " + skillName(file) + ": " + string(text))
					}
				case s.SpoilSkills:
					for _, file := range skillFiles(skillDirs) {
						if os.WriteFile(file, []byte("spoiled"), 0o600) != nil {
							os.Exit(2)
						}
					}
				case s.Absent != "":
					if _, err := os.Stat(filepath.Join(cwd, s.Absent)); err == nil {
						os.Exit(2)
					}
				case s.Crash != "":
					fmt.Fprintln(os.Stderr, s.Crash)
					os.Exit(3)
				case s.Stop != "":
					reason = s.Stop
				case s.Usage != nil:
					usage = s.Usage
				case s.Cost > 0:
					cumulative += s.Cost
					write(Message{Method: "session/update", Params: Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
						"sessionUpdate": "usage_update", "used": 1, "size": 1000, "cost": map[string]any{"amount": cumulative, "currency": "USD"}}})})
				}
			}
			result := map[string]any{"stopReason": reason}
			if usage != nil {
				result["usage"] = usage
			}
			write(Message{ID: msg.ID, Result: Raw(result)})
		default:
			if len(msg.ID) > 0 {
				write(Message{ID: msg.ID, Error: &RPCError{Code: -32601, Message: "unsupported"}})
			}
		}
	}
}

// skillFiles looks where Codex does: a skill straight in an added folder is not found.
func skillFiles(dirs []string) []string {
	var files []string
	for _, dir := range dirs {
		found, _ := filepath.Glob(filepath.Join(dir, ".agents", "skills", "*", "SKILL.md"))
		files = append(files, found...)
	}
	return files
}

func skillName(file string) string { return filepath.Base(filepath.Dir(file)) }

var draftID = regexp.MustCompile(`drf_[A-Za-z0-9_]+`)

// withDraftID lets a script revise the draft its previous call created: the string "$last_draft_id" becomes that id.
func withDraftID(args any, last string) any {
	raw, _ := json.Marshal(args)
	var out any
	_ = json.Unmarshal(bytes.ReplaceAll(raw, []byte("$last_draft_id"), []byte(last)), &out)
	return out
}

func callMCP(url, auth, name string, args any) string {
	body, _ := json.Marshal(map[string]any{"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": map[string]any{"name": name, "arguments": args}})
	req, err := http.NewRequest("POST", url, bytes.NewReader(body))
	if err != nil {
		return "MCP unavailable"
	}
	req.Header.Set("Authorization", auth)
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return "MCP unavailable: " + err.Error()
	}
	defer resp.Body.Close()
	data, _ := io.ReadAll(resp.Body)
	var out struct {
		Result struct {
			IsError bool                    `json:"isError"`
			Content []struct{ Text string } `json:"content"`
		} `json:"result"`
	}
	if resp.StatusCode != 200 || json.Unmarshal(data, &out) != nil || len(out.Result.Content) == 0 {
		return fmt.Sprintf("MCP failed: %d %s", resp.StatusCode, strings.TrimSpace(string(data)))
	}
	if out.Result.IsError {
		return "MCP error: " + out.Result.Content[0].Text
	}
	return "MCP ok: " + out.Result.Content[0].Text
}

type fakeModel struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}

func loadFakeModels() ([]fakeModel, string) {
	base := filepath.Base(os.Args[0])
	var b strings.Builder
	for _, r := range strings.ToUpper(base) {
		if (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') {
			b.WriteRune(r)
		} else {
			b.WriteByte('_')
		}
	}
	raw := os.Getenv("LEGOS_FAKE_MODELS_" + b.String())
	if raw == "" {
		raw = os.Getenv("LEGOS_FAKE_MODELS")
	}
	if raw == "" {
		return nil, ""
	}
	var models []fakeModel
	if json.Unmarshal([]byte(raw), &models) != nil || len(models) == 0 {
		return nil, ""
	}
	return models, models[0].ID
}
