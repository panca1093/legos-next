---
type: Standard
title: UI style
description: How we build and change screens - what every UI change keeps, what the design-system check allows, and how a new look gets into the design system.
tags: [ui, design-system, standard]
sources:
  - {id: agents-md, resource: "AGENTS.md at commit cb069857, sections UI rules, Design-system enforcement and Design changes"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-29T07:00:00+07:00"}
---

# UI style

For `web/` and `docs/design-system/`. How the app looks is in the [design system](../../design-system/README.md); this page is how to work on it.

## Every UI change

- **`web/` is the only source for screens.** Don't redesign what you were not asked to change. See every screen filled, on a throw-away server with sample data: `node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id look --sample`, then open `web_url` and pair with `daemon_url` and `pairing_code`; `cleanup --run-id look` afterwards.
- **Visual style follows the design system**: colours, type, spacing, radii, shadows and motion come only from the tokens (`tokens.css`, generated from `tokens.json`). No hex colours or pixel values written directly in components.
- Every UI PR includes screenshots of the changed screens before and after, in light and dark.
- Accessibility: text contrast 4.5:1 in both themes, keyboard reachable, visible focus.
- UI audit before a UI PR (from the repo root): `node scripts/ui-inventory.mjs` (components rebuilt by hand instead of using the design system). Fix what you caused and paste the output in the PR.

## Design-system enforcement

`npm run lint` runs `scripts/check-ds.mjs`, which fails on anything below. Fix the code, never the checker; a real gap goes to the design system first ([Design changes](#design-changes)).

- **Components:** every design-system component is imported from `virtual:legos-design-system` in `web/` (Button, IconButton, Field, Segmented, GoalCard, Status, AgentMark, Meter, ...). A filled `<button>` is `Button`; a text `<input>` is `Field`. A raw element with no matching component carries `data-ds-raw="<reason>"`.
- **Use only these:**

| | Allowed | Replace |
|---|---|---|
| Type | `text-display` `title` `heading` `body` `body-sm` `label` `overline` `mono` `mono-sm`; CSS `var(--type-<style>-size)` | `text-xs` `text-[11px]` `[11.5px]` → `label` · `text-[12px]` `[12.5px]` → `body-sm` · `text-sm` `[13px]` `[13.5px]` `[14px]` → `body` · `text-[10px]` `[10.5px]` → `overline` when uppercase, else `label` · `text-base` `lg` → `title` · `xl` and up → `display` · monospace: `mono` (12px), `mono-sm` (11px) |
| Spacing | `0 1 2 3 4 5 6 8 px auto` (4-32px); whole steps above `8` (`10`, `12`, `16`, ...) are layout offsets; CSS `var(--space-<n>)`, `0`, `1px` | half steps round up: `0.5`→`1`, `1.5`→`2`, `2.5`→`3`, `3.5`→`4`; `7` → `8` |
| Radius | `rounded-ds-xs` `sm` `md` `lg` `pill`, `rounded-full`; CSS `var(--ds-radius-<size>)` | `rounded` `rounded-sm` → `ds-xs` · `rounded-md` → `ds-sm` · `rounded-lg` `xl` → `ds-md` · `rounded-2xl` and up → `ds-lg` |
| Colour | `[var(--token)]` with a token or alias defined in `tokens.css` / `index.css` | `teal-500` `700` → `--accent` · `teal-600` `400` → `--accent-bright` · `teal-950` → `--deep` · `slate-900` `800` → `--primary` · `slate-950` → `--on-accent` · `white` → the `--on-*` of its background |
| Shadow | `shadow-[var(--shadow-frame)]`, `shadow-[var(--shadow-pop)]`, `shadow-none` | `shadow-2xs` `xs` `sm` → frame · `shadow-md` and up → pop |
| Weight | `font-normal` `medium` `semibold` | `font-bold` → `semibold` |

No hex, `rgb()` or pixel literal for type, spacing, radius, colour or shadow, in a class or in `index.css`; sizes (`w-`, `h-`, `max-w-`, `grid-cols-`, offsets) may stay literal. A hover on a filled background is `hover:opacity-90`, never the same colour.

## Design changes

The design system is the one standard; every new look goes into it, not only into a screen.

1. **Build it in `web/` on a branch**, with sample data and with tokens only, and show it to the owner before you build the rest. Reuse what exists (the composer card, `AgentFigure`, the decision card, `BTN`, menus). A pattern used in two places becomes one component.
2. **Put it in the design system in the same change**, in `docs/design-system/`: the component's `README.md` (first sentence is the summary, then props and rules), `preview.html`, its code in `components/bundle.js`, `bundle.css` and `index.d.ts`. After a change of `tokens.json` run `npm --prefix web run tokens`. A component that `web/` no longer uses is deleted, not kept.
3. **Send the same files to the artifact**, under `project/`. Three things exist only there: images as uploads, `tokens.css`, and the index `design-system.json`, which goes last with `lastChange`. Agent characters are made by `docs/design-system/agent-lineup` (see its README), never edited by hand.
4. **Retake the screenshots** of every changed screen in light and dark and put them in the PR. No screenshot goes into git; test scripts save to `/tmp/legos-shots`.
5. **Keep third-party images out of the repo.** Reference photos of other brands' products stay local; the repo is public.
