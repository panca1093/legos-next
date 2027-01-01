# ContextPopover

Compact capsule gauge in the composer footer that opens a floating popover showing context window occupancy, cache share, and counted tokens for a conversation or task.

- Props: `usage` (single conversation usage), `jobs` (one or more job usage rows), `limit`, `totalUsed`, `defaultOpen`.
- Used in both conversation chats (sessions and agent chats) and task pages, right-aligned in the bottom composer bar.
- Unknown values always read *unknown*, never `0`.
- Multi-segment bars use design-system emblem and status tokens (`emblem-blue`, `emblem-orange`, `emblem-teal`, `warn`, `emblem-indigo`, `line-strong`) and stop animating under `prefers-reduced-motion`.
