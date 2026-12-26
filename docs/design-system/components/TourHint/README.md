# TourHint

The card of the studio tour ("Show me around"): a step's title and text, its position ("2 of 5"), **Skip** and **Next**.

- Props: `title`, `body`, `step` (1-based), `total`, `onNext`, `onSkip`.
- On the last step (`step === total`) Next reads **Done**.
- The card has no position of its own. The app places it next to the element a step points at, outlines that element with a 2px accent ring over a light scrim, moves focus to the card, and ends the tour on Esc or Skip.
- Copy is one or two short sentences per step. The tour is offered at the end of the opening chat and can be replayed from the account menu.
