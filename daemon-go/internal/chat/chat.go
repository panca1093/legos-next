package chat

import (
	"fmt"
	"regexp"
	"strings"

	"factory/internal/store"
)

var mention = regexp.MustCompile(`^@([a-zA-Z0-9_.-]+)([ ,:]|$)`)

func Mention(text string) string {
	match := mention.FindStringSubmatch(text)
	if len(match) > 1 {
		return match[1]
	}
	return ""
}

func Latest(history []store.Object) string {
	for i := len(history) - 1; i >= 0; i-- {
		if author, _ := history[i]["author"].(map[string]any); author["kind"] == "user" {
			for _, part := range history[i]["parts"].([]any) {
				if item, _ := part.(map[string]any); item["type"] == "text" {
					text, _ := item["text"].(string)
					return text
				}
			}
		}
	}
	return ""
}

func Memory(notes []string) string {
	if len(notes) == 0 {
		return ""
	}
	return "Memory:\n- " + strings.Join(notes, "\n- ") + "\n"
}

func Compose(agentID, name, role, soul string, skills, notes []string, sources, history []store.Object) string {
	var prompt strings.Builder
	prompt.WriteString("Agent: " + name + " (" + role + ")\n" + soul + "\n")
	prompt.WriteString("Work only in the active workspace. Run commands directly: the client asks the user for approval when one needs it, so never ask for permission in chat.\n")
	prompt.WriteString("For multi-step work, if you can lead, call the goal_propose tool instead of doing it all in chat.\n")
	if len(skills) > 0 {
		prompt.WriteString("Skills: " + strings.Join(skills, ", ") + "\n")
	}
	prompt.WriteString(Memory(notes))
	for _, source := range sources {
		where, _ := source["path"].(string)
		if where == "" {
			where, _ = source["url"].(string)
		}
		prompt.WriteString(fmt.Sprintf("Space source: %v (%v) %s\n", source["name"], source["kind"], where))
	}
	for _, msg := range history {
		author, _ := msg["author"].(map[string]any)
		for _, part := range msg["parts"].([]any) {
			item, _ := part.(map[string]any)
			if item["type"] == "text" && (author["kind"] == "user" || author["agent_id"] == agentID) {
				prompt.WriteString(fmt.Sprintf("%s: %s\n", author["kind"], item["text"]))
			}
		}
	}
	return prompt.String()
}
