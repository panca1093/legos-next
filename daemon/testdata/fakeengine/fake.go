package fakeengine

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"os"

	"factory/internal/acp"
)

func Run() {
	if os.Getenv("LEGOS_FAKE_SCRIPT") != "" {
		runScripted()
		return
	}
	scan := bufio.NewScanner(os.Stdin)
	read := func() acp.Message {
		if !scan.Scan() {
			os.Exit(2)
		}
		var msg acp.Message
		if json.Unmarshal(scan.Bytes(), &msg) != nil {
			os.Exit(2)
		}
		return msg
	}
	write := func(msg acp.Message) {
		msg.JSONRPC = "2.0"
		if err := json.NewEncoder(os.Stdout).Encode(msg); err != nil {
			os.Exit(2)
		}
	}
	update := func(text string) {
		write(acp.Message{Method: "session/update", Params: acp.Raw(map[string]any{"sessionId": "fixture", "update": map[string]any{
			"sessionUpdate": "agent_message_chunk", "content": map[string]any{"type": "text", "text": text},
		}})})
	}
	init := read()
	if init.Method != "initialize" || !bytes.Contains(init.Params, []byte(`"version":`)) {
		os.Exit(2)
	}
	write(acp.Message{ID: init.ID, Result: acp.Raw(map[string]any{"protocolVersion": 1, "agentCapabilities": map[string]any{}})})
	session := read()
	if _, err := os.Stat("probe.txt"); err != nil {
		os.Exit(2)
	}
	write(acp.Message{ID: session.ID, Result: acp.Raw(map[string]any{"sessionId": "fixture"})})
	prompt := read()
	update("Ready. ")
	write(acp.Message{ID: acp.Raw("approval"), Method: "session/request_permission", Params: acp.Raw(map[string]any{
		"sessionId": "fixture", "toolCall": map[string]any{"toolCallId": "tool", "kind": "execute", "title": "printf ready"},
		"options": []map[string]any{{"optionId": "yes", "name": "Allow once", "kind": "allow_once"}, {"optionId": "no", "name": "Reject", "kind": "reject_once"}},
	})})
	answer := read()
	if string(answer.ID) != `"approval"` || !bytes.Contains(answer.Result, []byte(`"optionId":"yes"`)) {
		os.Exit(2)
	}
	update("Approved.")
	write(acp.Message{ID: prompt.ID, Result: acp.Raw(map[string]any{"stopReason": "end_turn"})})
	for turn := 2; scan.Scan(); turn++ {
		var next acp.Message
		if json.Unmarshal(scan.Bytes(), &next) != nil || next.Method != "session/prompt" {
			turn--
			continue
		}
		update(fmt.Sprintf("Turn %d.", turn))
		write(acp.Message{ID: next.ID, Result: acp.Raw(map[string]any{"stopReason": "end_turn"})})
	}
	os.Exit(0)
}
