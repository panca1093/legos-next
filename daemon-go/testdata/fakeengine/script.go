package fakeengine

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

	"factory/internal/acp"
)

// Script file (LEGOS_FAKE_SCRIPT): {"<agent name>": [[step, …], …]}. The Nth prompt runs the Nth turn; the last repeats.
// LEGOS_FAKE_NEW_LOG records session/new params; available_commands_update lists each additionalDirectories skill slug (or LEGOS_FAKE_COMMANDS).
// Steps: {"skills":true} (echo additionalDirectories) {"text":"…"} {"write":{"path":"…","content":"…"}} {"sleep_ms":N}
//
//	{"permission":{"kind":"execute","title":"…"}} {"mcp":"tool","args":{…}} {"stop":"end_turn"} {"usage":{"totalTokens":N}}
type step struct {
	Text       string                          `json:"text"`
	Write      *struct{ Path, Content string } `json:"write"`
	SleepMS    int                             `json:"sleep_ms"`
	Permission *struct{ Kind, Title string }   `json:"permission"`
	MCP        string                          `json:"mcp"`
	Args       any                             `json:"args"`
	Stop       string                          `json:"stop"`
	Skills     bool                            `json:"skills"`
	Absent     string                          `json:"absent"`
	Usage      map[string]any                  `json:"usage"`
	Tool       map[string]any                  `json:"tool"`
	Cost       float64                         `json:"cost"`
}

var agentName = regexp.MustCompile(`Agent: (\S+) \(`)

func runScripted() {
	scan := bufio.NewScanner(os.Stdin)
	scan.Buffer(make([]byte, 64<<10), 16<<20)
	read := func() (acp.Message, bool) {
		if !scan.Scan() {
			return acp.Message{}, false
		}
		var msg acp.Message
		if json.Unmarshal(scan.Bytes(), &msg) != nil {
			os.Exit(2)
		}
		return msg, true
	}
	write := func(msg acp.Message) {
		msg.JSONRPC = "2.0"
		if json.NewEncoder(os.Stdout).Encode(msg) != nil {
			os.Exit(2)
		}
	}
	update := func(text string) {
		write(acp.Message{Method: "session/update", Params: acp.Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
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
	prompts, cwd, cumulative := 0, "", 0.0
	cwd, _ = os.Getwd()
	for msg, ok := read(); ok; msg, ok = read() {
		if path := os.Getenv("LEGOS_FAKE_LOG"); path != "" {
			if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
				fmt.Fprintln(f, msg.Method)
				f.Close()
			}
		}
		switch msg.Method {
		case "initialize":
			write(acp.Message{ID: msg.ID, Result: acp.Raw(map[string]any{"protocolVersion": 1, "agentCapabilities": map[string]any{"mcpCapabilities": map[string]any{"http": true}}})})
		case "session/new", "session/load":
			if reason := os.Getenv("LEGOS_FAKE_FAIL_NEW"); reason != "" {
				write(acp.Message{ID: msg.ID, Error: &acp.RPCError{Code: -32000, Message: reason}})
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
			write(acp.Message{ID: msg.ID, Result: acp.Raw(map[string]any{"sessionId": "fixture"})})
			if path := os.Getenv("LEGOS_FAKE_NEW_LOG"); path != "" {
				if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
					fmt.Fprintf(f, "%s\n", msg.Params)
					f.Close()
				}
			}
			commands, override := []map[string]any{}, os.Getenv("LEGOS_FAKE_COMMANDS")
			for _, dir := range params.AdditionalDirectories {
				commands = append(commands, map[string]any{"name": filepath.Base(filepath.Dir(dir)), "description": "skill"})
			}
			if override != "" {
				commands = []map[string]any{{"name": override, "description": "other"}}
			}
			if len(commands) > 0 {
				write(acp.Message{Method: "session/update", Params: acp.Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
					"sessionUpdate": "available_commands_update", "availableCommands": commands}})})
			}
		case "session/prompt":
			if path := os.Getenv("LEGOS_FAKE_PROMPT_LOG"); path != "" {
				if f, err := os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600); err == nil {
					fmt.Fprintf(f, "%s\n", msg.Params)
					f.Close()
				}
			}
			if prompts == 0 {
				var p struct{ Prompt []struct{ Text string } }
				_ = json.Unmarshal(msg.Params, &p)
				if len(p.Prompt) > 0 {
					if m := agentName.FindStringSubmatch(p.Prompt[0].Text); m != nil {
						turns = script[m[1]]
					}
				}
			}
			var steps []step
			if len(turns) > 0 {
				steps = turns[min(prompts, len(turns)-1)]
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
					write(acp.Message{Method: "session/update", Params: acp.Raw(map[string]any{"sessionId": "fixture", "update": s.Tool})})
				case s.Write != nil:
					path := filepath.Join(cwd, s.Write.Path)
					_ = os.MkdirAll(filepath.Dir(path), 0o755)
					if os.WriteFile(path, []byte(s.Write.Content), 0o644) != nil {
						os.Exit(2)
					}
				case s.SleepMS > 0:
					time.Sleep(time.Duration(s.SleepMS) * time.Millisecond)
				case s.Permission != nil:
					id := fmt.Sprintf("perm-%d", prompts)
					write(acp.Message{ID: acp.Raw(id), Method: "session/request_permission", Params: acp.Raw(map[string]any{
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
							}
							break
						}
					}
				case s.MCP != "":
					update(callMCP(mcpURL, mcpAuth, s.MCP, s.Args))
				case s.Skills:
					update("skills:" + strings.Join(skillDirs, ","))
				case s.Absent != "":
					if _, err := os.Stat(filepath.Join(cwd, s.Absent)); err == nil {
						os.Exit(2)
					}
				case s.Stop != "":
					reason = s.Stop
				case s.Usage != nil:
					usage = s.Usage
				case s.Cost > 0:
					cumulative += s.Cost
					write(acp.Message{Method: "session/update", Params: acp.Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
						"sessionUpdate": "usage_update", "used": 1, "size": 1000, "cost": map[string]any{"amount": cumulative, "currency": "USD"}}})})
				}
			}
			result := map[string]any{"stopReason": reason}
			if usage != nil {
				result["usage"] = usage
			}
			write(acp.Message{ID: msg.ID, Result: acp.Raw(result)})
		default:
			if len(msg.ID) > 0 {
				write(acp.Message{ID: msg.ID, Error: &acp.RPCError{Code: -32601, Message: "unsupported"}})
			}
		}
	}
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
