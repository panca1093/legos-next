# ChatCorner

A chat has no header bar: its title is the tab, and this small `surface-2` pill sits in the top-right corner of the thread with the agents in the chat and the conversation settings.

- Props: `agents` (`AgentMark` props; `working: true` draws the spinner ring), `extra` (one more icon control, e.g. the chat/terminal toggle), `onSettings` (`null` hides the settings button).
- Only the agents in this chat, icon-only, at `sm`. The ring is the only status shown here; goal status lives in the tab dot and the sidebar.
- Flat: no shadow, no border. The thread scrolls under it, so give the thread a 48px top inset.
