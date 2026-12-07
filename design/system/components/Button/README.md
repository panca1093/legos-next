# Button

Pill buttons: `primary` (ink pill) for the one thing a screen is for, `accent` for commit actions inside cards (Start, Allow, Merge), `quiet` for alternatives, `ghost` for toolbars, `danger` for Deny/Discard.

- Props: `variant` primary|accent|quiet|ghost|danger, `size` sm|md|lg, `icon`, `trailing`, `disabled`, `onClick`, children (verb-first label).
- At most one `primary` per screen and one `accent` per card.
- Labels are verb-first, sentence case: “Start goal”, “Allow once”, “Merge to main”. Never “OK” or “Submit”.
- Use `lg` only in onboarding and empty states.
