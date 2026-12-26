# IconButton

Square icon-only control for toolbars, pane headers and rows; `label` is required (tooltip and accessible name).

- Props: `icon`, `label` (required), `pressed` for toggles, `dot` for a pending approval behind it, `size` sm|md.
- `dot` is warn-coloured and means only “something needs you here”.
- `reveal`: shows the words beside the icon on hover and keyboard focus (`true` uses `label`, a string uses that). For actions on a quiet page, such as Edit on a document.
