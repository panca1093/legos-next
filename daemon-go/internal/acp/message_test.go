package acp

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestMessageEncodesLowercaseID(t *testing.T) {
	b, err := json.Marshal(Message{JSONRPC: "2.0", ID: json.RawMessage("7"), Method: "initialize"})
	if err != nil || !strings.Contains(string(b), `"id":7`) || strings.Contains(string(b), `"ID"`) {
		t.Fatalf("frame = %s (%v)", b, err)
	}
}
