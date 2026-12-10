# AgentMark

An agent is its character plus its name; the engine (Claude, Codex, Antigravity, pi) is metadata, shown only at `lg` or in tooltips.

- Props: `name`, `character` `{src, anim}`, `role` planner|builder|reviewer|writer|researcher, `engine`, `size` sm|md|lg, `active`, `iconOnly`.
- Identity is character + name (`AgentCharacter`); the role glyph is the fallback when no character is given. No letter avatars and no per-agent colours. Only `lg` plays the character's loop.
- `active` (accent tint) marks the agent currently speaking or selected.
- Agents are user-made; engines are swappable plumbing. Never lead with the engine name.
