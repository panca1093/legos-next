# Button

Pill buttons: `primary` (ink pill) for the one thing a screen is for, `accent` for commit actions inside cards (Start, Allow, Merge), `quiet` for alternatives, `ghost` for toolbars, `danger` for Deny/Discard.

- Props: `variant` primary|accent|quiet|ghost|danger, `size` sm|md|lg, `icon`, `trailing`, `disabled`, `busy`, `onClick`, children (verb-first label).
- At most one `primary` per screen and one `accent` per card.
- Labels are verb-first, sentence case: “Start goal”, “Allow once”, “Merge to main”. Never “OK” or “Submit”.
- `busy`: pass `false` at rest and `true` while the action runs. The label folds away and the pill becomes a round spinner; clicks are ignored and the accessible name stays. Used by the buttons that decide a card.
- In a decision card the refusal (Decline, Reject, Deny) has the `x` icon and sits at the far right, away from the accept button.
- Use `lg` only in onboarding and empty states.
