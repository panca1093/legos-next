package goal

import (
	"fmt"
	"slices"
	"strings"
)

const (
	DefaultMinutes = 30
	DefaultTokens  = 80000
	maxMinutes     = 24 * 60
	maxTokens      = 10_000_000
)

// PlanError carries the REST/MCP error code (plan_invalid or outside_space) and a reason the agent can act on.
type PlanError struct{ Code, Reason string }

func (e *PlanError) Error() string { return e.Code + ": " + e.Reason }

type AgentInfo struct {
	ID      string
	Allowed bool // permitted in the plan's space
	MCP     bool // engine speaks MCP over HTTP, so it can review
}

// Env is the lookup data a plan is validated against: agents by name, repo sources of the space (name → ID).
type Env struct {
	Agents map[string]AgentInfo
	Repos  map[string]string
}

func invalid(format string, args ...any) error {
	return &PlanError{"plan_invalid", fmt.Sprintf(format, args...)}
}

// ValidatePlan fills default limits in p and returns a *PlanError for the first problem found.
func ValidatePlan(p *Plan, env Env) error {
	if p.Title == "" || len(p.Issues) == 0 {
		return invalid("a plan needs a title and at least one issue")
	}
	if p.Limits.Minutes == 0 {
		p.Limits.Minutes = DefaultMinutes
	}
	if p.Limits.Tokens == 0 {
		p.Limits.Tokens = DefaultTokens
	}
	if p.Limits.Minutes < 0 || p.Limits.Minutes > maxMinutes || p.Limits.Tokens < 0 || p.Limits.Tokens > maxTokens {
		return invalid("limits out of range: minutes 1-%d, tokens 1-%d", maxMinutes, maxTokens)
	}
	for _, c := range p.Checks {
		if !slices.Contains([]string{"command", "http", "review"}, c.Kind) {
			return invalid("unknown check kind %q", c.Kind)
		}
		if run, _ := c.Spec["run"].(string); c.Kind == "command" && strings.TrimSpace(run) == "" {
			return invalid("a command check needs spec.run, the shell command to run")
		}
		if url, _ := c.Spec["url"].(string); c.Kind == "http" && url == "" {
			return invalid("an http check needs spec.url")
		}
		if name, _ := c.Spec["agent"].(string); c.Kind == "review" && name != "" {
			if err := checkAgent(env, name, true); err != nil {
				return err
			}
		}
	}
	needs := map[string][]string{}
	editSource := ""
	for i := range p.Issues {
		j := &p.Issues[i]
		if j.Kind == "" {
			j.Kind = "edit"
		}
		if j.Key == "" || needs[j.Key] != nil {
			return invalid("issue keys must be unique and non-empty (%q)", j.Key)
		}
		needs[j.Key] = append([]string{}, j.Needs...)
		if !slices.Contains([]string{"edit", "review", "read"}, j.Kind) {
			return invalid("issue %s: unknown kind %q", j.Key, j.Kind)
		}
		if err := checkAgent(env, j.Agent, j.Kind == "review"); err != nil {
			return err
		}
		if j.Kind == "edit" && j.Source == "" && len(env.Repos) == 1 {
			for name := range env.Repos {
				j.Source = name
			}
		}
		if _, ok := env.Repos[j.Source]; j.Source != "" && !ok {
			return &PlanError{"outside_space", fmt.Sprintf("issue %s: %q is not a repo source in this space", j.Key, j.Source)}
		}
		if j.Kind == "edit" && j.Source != "" {
			if editSource != "" && editSource != j.Source {
				return invalid("edit issues may change only one repo (%s and %s)", editSource, j.Source)
			}
			editSource = j.Source
		}
	}
	for _, j := range p.Issues {
		for _, n := range j.Needs {
			if _, ok := needs[n]; !ok {
				return invalid("issue %s needs unknown issue %q", j.Key, n)
			}
		}
	}
	reach := map[string]map[string]bool{}
	var visit func(key string, path []string) error
	visit = func(key string, path []string) error {
		if reach[key] != nil {
			return nil
		}
		if slices.Contains(path, key) {
			return invalid("needs form a cycle through %s", key)
		}
		all := map[string]bool{}
		for _, n := range needs[key] {
			if err := visit(n, append(path, key)); err != nil {
				return err
			}
			all[n] = true
			for k := range reach[n] {
				all[k] = true
			}
		}
		reach[key] = all
		return nil
	}
	for _, j := range p.Issues {
		if err := visit(j.Key, nil); err != nil {
			return err
		}
	}
	for _, r := range p.Issues {
		for _, e := range p.Issues {
			if r.Kind == "review" && e.Kind == "edit" && !reach[r.Key][e.Key] {
				return invalid("review issue %s must need editing issue %s", r.Key, e.Key)
			}
		}
	}
	return nil
}

func checkAgent(env Env, name string, needsMCP bool) error {
	a, ok := env.Agents[name]
	switch {
	case !ok:
		return invalid("unknown agent %q", name)
	case !a.Allowed:
		return invalid("agent %q is not allowed in this space", name)
	case needsMCP && !a.MCP:
		return invalid("agent %q runs on an engine without MCP over HTTP and cannot review", name)
	}
	return nil
}
