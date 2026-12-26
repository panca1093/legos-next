# Design

`system/` is a copy of the **Legos Studio Design System** artifact (brand book, tokens, 20 component specs with previews, bundle). Copied 2026-12-07 from artifact version `1796619517-c3c9`.

Which source wins:

| Question | Source of truth |
|---|---|
| Colours, type, spacing, radii, shadows, motion, layout widths | `system/tokens.json` |
| Component look and states (button, card, status, meter, diff…) | `system/components/*` and `system/README.md` |
| Which screens and features exist, layout, navigation, flows | `web/` |
| Product rules (PR-only goals, A2A, Home-only, budgets…) | `docs/wiki/decisions.md` and the specs in `.agents/adr-docs/` |

The design system predates some decisions: its flow still shows a local merge and it has no Org chart/A2A, MCP or Skills screens. Where it disagrees with `web/` or the docs on features, follow those; for visual style, follow the design system.

To change a token: edit it in the artifact, copy its `tokens.json` to `design/system/`, then run `npm --prefix web run tokens`.
