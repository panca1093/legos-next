# Design system

The source of truth is the **Legos Studio Design System** artifact (tokens, components, brand book). This app consumes its tokens:

- `design/tokens.json` is the same file as the artifact's `tokens.json`.
- `npm run tokens` generates `src/tokens.css` from it. Never edit `src/tokens.css` by hand.
- `src/index.css` aliases the older variable names the components use (`--ink-muted`, `--surface-hover`, …) to those tokens and maps Tailwind's teal and slate shades to `accent`, `primary` and `on-accent`.

To change a token: edit it in the artifact, copy its `tokens.json` here, run `npm run tokens`.
