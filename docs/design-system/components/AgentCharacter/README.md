# AgentCharacter

The agent's character: a square bust from the agent lineup, still or looping.

- Props: `src` (still PNG), `anim` (WebP loop), `size` sm 24 | md 40 | lg 96, `still`, `alt`.
- Four characters: Mechanic, Planner, Flyer, Maker (`assets/Agents`). The orchestrator starts as Planner; a new agent gets the next one in turn; the person changes it in the agent's Hire/Edit drawer, never in onboarding.
- Play the loop only for one large figure (Ready screen, chat header, agent detail). Lists, chat messages and anything under 40px use the still. Under reduced motion the loop never plays.
- Characters are agent identities, not engine logos: never put one on an engine tile.
