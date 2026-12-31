# Work records: what do I write, and where?

## Where does it go?

| Place | Answers | Changes |
|---|---|---|
| `docs/architecture/<idea>.md` | Why, and which options are there? | During the brainstorm |
| `.agents/adr-docs/spec-<feature>.md` | What did we decide? | When a decision changes |
| `.agents/adr-docs/plan-<feature>.md` | Which steps, and how far are we? | While building |
| `docs/wiki/` | How does it work now, and what are our standards? | When a feature is finished |
| `.agents/refs/` | The same in short: how do I work here? | Rarely |

## Which ones do I need?

```
big idea:    architecture -> one or more (spec + plan) -> wiki
small work:  plan -> wiki, only if the way it works or a standard changed
```

## Rules

1. **A big idea starts in `architecture/`.** The page lists the specs that came out of it, and each of those specs links back.
2. **Smaller work needs no architecture page.** A feature with decisions gets a spec and a plan. A fix or clean-up without decisions gets only a plan.
3. **A decision lives in one place, the spec.** The architecture page keeps the options and links to the choice.
4. **A feature is done when the wiki is up to date,** in the same PR as the last step.
5. **The wiki describes only what is built.** Plans and ideas do not go there.
6. **No pages afterwards for the sake of the rule.** Features that are already built get no architecture page.

## Writing them

- **Names:** the feature in plain words, such as `spec-auto-memory.md`. No code numbers.
- **Start of a spec or plan:** status, start date and PR links. A plan has a line that starts with `Status:`, written as it will be true after the merge.
- **Spec:** problem, decisions, behaviour, acceptance. Each acceptance point has a number (`R1`, `R2`) that tests, plan and review use. Without a spec, the plan numbers them.
- **A rule that depends on something that changes** lists the states, histories and ways in it covers, and says what happens in all others, also when what it needs is missing.
- **Plan:** steps, each with its rule numbers, files and check; results; what is left.
- **A rule stands without its story.** Name a case only when the rule is hard to understand without it; the history belongs in the wiki.
- **A follow-up PR** updates the same files.
- **The repo is public:** no private data.
- The wiki uses the [Open Knowledge Format](https://github.com/open-knowledge-format/open-knowledge-format/blob/main/SPEC.md): one topic per page, a header with at least `type`, normal relative links, and an `index.md` in each folder.

All features and their status: [adr-docs](../adr-docs/README.md).

## When behaviour changes

A script cannot see that a sentence no longer fits the code (owner, 2026-12-31).

1. **Search for the old sentence, not only the old name.** Look in `.agents/`, `docs/`, `api/openapi.yaml`, the `verify-legos` entries, comments in the code and `README.md`, for what a user or an agent was told before. Correct every place in the same pull request.
2. **After a repair, search again.** A changed spec makes comments and other documents old that nobody touched.
3. **Read the whole text of the pull request again** after every repair, not only the part that changed: results, commits, "not needed" and who approved what.

## Open points

What is left after a feature is done goes to the [backlog](../adr-docs/backlog.md), one line each. `docs/architecture/` starts with the first new big idea.
