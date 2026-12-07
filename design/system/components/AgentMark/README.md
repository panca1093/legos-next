# AgentMark

An agent is a role glyph plus its name; the engine (Claude, Codex, Antigravity, pi) is metadata, shown only at `lg` or in tooltips.

- Props: `name`, `role` planner|builder|reviewer|writer|researcher, `engine`, `size` sm|md|lg, `active`, `iconOnly`.
- No letter avatars and no per-agent colours: identity is glyph + name. `active` (accent tint) marks the agent currently speaking or selected.
- Agents are user-made; engines are swappable plumbing. Never lead with the engine name.
