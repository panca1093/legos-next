# UI prototype

**Live:** https://claude.ai/artifact/B8ev4Qekjk79oQjLJVy9QK (private to you; share it from the canvas).
Open it, pick the **Light theme** or **Dark theme** page, and press **Play** on "Play · Legos Workspace Agents Studio".

This folder is a source snapshot of the canvas (version `1796453365-24bb`, 2026-12-05). The `.dc.html` files are canvas artboards: they need the canvas runtime (`support.js`, served by the canvas) and do **not** open directly in a browser.

| File | What it is |
|---|---|
| `App.dc.html` | The whole interactive app: rail, space tree, session/file tabs, chat with inline cards, right panel, Agents and Metrics pages. Props: `theme` (light/dark), `start` (moment) |
| `Phone.dc.html` | Phone companion snapshot with Home, Metrics, and Nodes. The target mobile design includes session chat and inline approvals ([design system](../docs/05-design-system.md#3-layout)). |
| `DarkApp.dc.html`, `PhoneDark.dc.html` | Dark-theme frames importing the two above |
| `light-0N-*.dc.html`, `dark-0N-*.dc.html` | One frame per moment (empty, proposal, approval, review, done, editor, memory, agents, metrics) |
| `app.css` | Theme tokens and utility classes; same values as [docs/05-design-system.md](../docs/05-design-system.md) |
| `canvas.json` | Canvas layout: pages, frame positions, notes |

The desktop snapshot demonstrates later-scope features as mock interactions. In the goal-met card, Open a PR invokes the mock merge handler. The snapshot still lists Gemini CLI. The P0 design uses Antigravity for the Google harness. PR creation is P1. Antigravity via ACP is in the M1 headless scope.

To change the prototype, edit it on the canvas (or ask Claude), then refresh this snapshot. The canvas is the live source of truth.
