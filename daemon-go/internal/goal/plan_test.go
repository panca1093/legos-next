package goal

import (
	"errors"
	"strings"
	"testing"
)

func TestValidatePlan(t *testing.T) {
	env := Env{
		Agents: map[string]AgentInfo{"Kai": {ID: "a1", Allowed: true, MCP: true}, "Pip": {ID: "a2", Allowed: true}, "Out": {ID: "a3", MCP: true}},
		Repos:  map[string]string{"api": "s1", "web": "s2"},
	}
	edit := IssueSpec{Key: "impl", Agent: "Kai", Kind: "edit", Source: "api", Title: "t"}
	review := IssueSpec{Key: "rev", Agent: "Kai", Kind: "review", Source: "api", Title: "t", Needs: []string{"impl"}}
	cases := []struct {
		name, code, want string
		mut              func(*Plan)
	}{
		{"valid", "", "", nil},
		{"unknown agent", "plan_invalid", "unknown agent", func(p *Plan) { p.Issues[0].Agent = "Nobody" }},
		{"agent outside space", "plan_invalid", "not allowed", func(p *Plan) { p.Issues[0].Agent = "Out" }},
		{"review on no-MCP engine", "plan_invalid", "without MCP", func(p *Plan) { p.Issues[1].Agent = "Pip" }},
		{"edit on no-MCP engine is fine", "", "", func(p *Plan) { p.Issues[0].Agent = "Pip" }},
		{"two edit repos", "plan_invalid", "only one repo", func(p *Plan) {
			p.Issues = append(p.Issues, IssueSpec{Key: "web", Agent: "Kai", Kind: "edit", Source: "web"})
		}},
		{"source not in space", "outside_space", "not a repo", func(p *Plan) { p.Issues[0].Source = "other" }},
		{"unknown need", "plan_invalid", "unknown issue", func(p *Plan) { p.Issues[1].Needs = []string{"zzz"} }},
		{"cycle", "plan_invalid", "cycle", func(p *Plan) { p.Issues[0].Needs = []string{"rev"} }},
		{"review misses edit", "plan_invalid", "must need", func(p *Plan) { p.Issues[1].Needs = nil }},
		{"review needs edit transitively", "", "", func(p *Plan) {
			p.Issues = []IssueSpec{edit, {Key: "mid", Agent: "Kai", Kind: "read", Needs: []string{"impl"}}, {Key: "rev", Agent: "Kai", Kind: "review", Needs: []string{"mid"}}}
		}},
		{"bad check kind", "plan_invalid", "check kind", func(p *Plan) { p.Checks[0].Kind = "magic" }},
		{"command check without run", "plan_invalid", "spec.run", func(p *Plan) { p.Checks[0].Spec = map[string]any{"cmd": "go test"} }},
		{"http check without url", "plan_invalid", "spec.url", func(p *Plan) { p.Checks[0] = CheckSpec{Kind: "http", Spec: map[string]any{}} }},
		{"bad issue kind", "plan_invalid", "unknown kind", func(p *Plan) { p.Issues[0].Kind = "x" }},
		{"duplicate key", "plan_invalid", "unique", func(p *Plan) { p.Issues[1].Key = "impl" }},
		{"limits too high", "plan_invalid", "out of range", func(p *Plan) { p.Limits.Minutes = 99999 }},
		{"negative tokens", "plan_invalid", "out of range", func(p *Plan) { p.Limits.Tokens = -1 }},
		{"no title", "plan_invalid", "title", func(p *Plan) { p.Title = "" }},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			p := &Plan{Title: "g", Checks: []CheckSpec{{Kind: "command", Spec: map[string]any{"run": "go test ./..."}}}, Issues: []IssueSpec{edit, review}}
			if c.mut != nil {
				c.mut(p)
			}
			err := ValidatePlan(p, env)
			var pe *PlanError
			if c.code == "" {
				if err != nil || p.Limits.Minutes != DefaultMinutes || p.Limits.Tokens != DefaultTokens {
					t.Fatalf("want valid with defaults, got %v %+v", err, p.Limits)
				}
				return
			}
			if !errors.As(err, &pe) || pe.Code != c.code || !strings.Contains(pe.Reason, c.want) {
				t.Fatalf("got %v, want %s containing %q", err, c.code, c.want)
			}
		})
	}
}

func TestValidatePlanDefaultsEditSourceToTheOnlyRepo(t *testing.T) {
	p := &Plan{Title: "g", Issues: []IssueSpec{{Key: "impl", Agent: "Kai", Kind: "edit"}}}
	env := Env{Agents: map[string]AgentInfo{"Kai": {ID: "a1", Allowed: true}}, Repos: map[string]string{"api": "s1"}}
	if err := ValidatePlan(p, env); err != nil || p.Issues[0].Source != "api" {
		t.Fatalf("got %v, source %q", err, p.Issues[0].Source)
	}
	env.Repos["web"] = "s2"
	p.Issues[0].Source = ""
	if err := ValidatePlan(p, env); err != nil || p.Issues[0].Source != "" {
		t.Fatalf("two repos must not pick one: %v, source %q", err, p.Issues[0].Source)
	}
}
