# RowMenu

The **⋯** menu on a list row (a session in the sidebar), also opened by right-click on the row.

- Props: `label`, `items` `{label, icon, onSelect, danger, disabledReason}`.
- The trigger shows on row hover or focus; the menu is a `shadow-pop` surface under it.
- An unavailable item stays in the list, disabled, with its reason under the label ("Stop it first: it is running or waiting on you"), so the user learns why instead of looking for a missing action.
- Destructive items are `danger`, last, and end with "…" when they ask before acting.
