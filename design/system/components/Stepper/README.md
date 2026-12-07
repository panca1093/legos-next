# Stepper

Numbered steps for onboarding and multi-step flows; vertical in panels, `horizontal` in a top strip.

- Props: `steps` (labels), `current` index, `horizontal`, `onSelect(i)` to revisit finished steps, `freeNav` to allow jumping to any step (prototype and tour strips only).
- Finished steps show a check and stay clickable; future steps are not.
