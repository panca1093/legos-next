---
type: Standard
title: Design rules beyond the design system
description: Rules for screens that the design system does not hold, such as charts, keyboard use and calm status.
tags: [design, accessibility, standard]
sources:
  - {id: old-docs, resource: "docs/v0.2.0/05-design-system.md at commit 474004d"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T12:00:00+07:00"}
---

# Design rules beyond the design system

Colours, type, spacing, components, words and layout are in the [design system](../../../design/system/README.md). What code may use is in [AGENTS.md](../../../AGENTS.md). This page has only what neither of them says.[^old-docs]

- **The conversation is the middle.** Panels at the sides can always be folded away.
- **Agents have a face, engines are plumbing.** Never use the logo of a vendor as an agent.
- **Quiet in lists, clear in cards.** A dense row shows only an icon with a tooltip. A card or banner also says it in a word.
- **A chat gets only its own context.** A chat about one repo attaches that repo and the documents of its space, nothing else.
- **Nothing jumps.** Text that streams in does not move earlier messages, and numbers in columns have equal width.

## Charts

- One colour per measure, one scale per chart, and the value written next to it.
- Never tell categories apart by colour alone: add a pattern and a legend.
- Every chart has a text version for a screen reader.

## Keyboard and screen reader

- Everything works without a mouse, dividers included. `Esc` closes menus and dialogs.
- A button with only an icon has a name and a tooltip.
- Text has a contrast of at least 4.5:1, borders of controls 3:1. A new pair of colours is measured in both themes.
- A question for permission is announced at once, "typing" politely.

[^old-docs]: Token values, sizes and component lists of that document were dropped, because the design system has newer ones.
